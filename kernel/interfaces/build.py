#!/usr/bin/env python3
"""Build and inject the C++20 Raspberry Pi 5 (BCM2712) hardware driver
suite (`pi5_kext`) into macOS 27.2.1 `vma2_arm64_e.img`.

Memory placement inside Apple's Xsan file system (acfs), which host_kext.py puts out of service:
  - RX (.text)          : 0xfffffe0009a50000 .. 0xfffffe0009ae1830 (582 KiB max, up to acfs's start function)
  - EL1 support         : 0xfffffe0009ae4000 .. 0xfffffe0009ae8000 ( 16 KiB, translation/el1.py)
  - Add-on slot         : 0xfffffe0009ae8000 .. 0xfffffe0009af8000 ( 64 KiB, addon_slot.h)
  - RO (.rodata)        : 0xfffffe0009af8000 .. 0xfffffe0009b20774 (161 KiB max, up to acfs's import stubs)
  - RW (.data + .bss)   : 0xfffffe000adfc000 .. 0xfffffe000ae0d404 ( 69 KiB max, acfs's zeroed data)

Single-instruction hook in bsd_init:
  - 0xfffffe000a474e8c: `bl _IOFindBSDRoot` -> `bl pectin_find_bsd_root`
"""

from __future__ import annotations

import argparse
import os
import re
import shutil
import struct
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))
from freestanding import build_host_tool
from kernel.interfaces import apple_usb, bindings, host_kext
from kernel.translation.el1 import KEPT_SITES_VA, SHIM_REGION, SHIM_VA, VIRT_BASE, branch

# Page aligned, so that no section's alignment moves its start.
KEXT_RX_VA = 0xfffffe0009a50000
KEXT_RX_MAX = 0x91830  # up to acfs's start function, which XNU still calls
KEXT_RO_VA = 0xfffffe0009af8000
KEXT_RO_MAX = 0x28774  # up to acfs's import stubs
KEXT_RW_VA = KEPT_SITES_VA
KEXT_RW_MAX = 0x11404  # up to the end of acfs's __bss
HOOK_BL_VA = 0xfffffe000a474e8c
HOOK_EXPECTED_INSN = 0x940d1847  # bl 0xfffffe000a7bafa8 (_IOFindBSDRoot)
VMM_HOOK_VA = 0xfffffe000a58961c
VMM_HOOK_EXPECTED_INSN = 0xd503237f  # pacibsp at sysctl_hv_vmm_present

# The add-on slot (addon_slot.h), empty as built, between the EL1 support and the constants.
ADDON_SLOT_BYTES = 0x10000
ADDON_SLOT_VA = SHIM_VA + SHIM_REGION
assert KEXT_RX_VA + KEXT_RX_MAX <= SHIM_VA and ADDON_SLOT_VA + ADDON_SLOT_BYTES == KEXT_RO_VA


def empty_addon_slot() -> bytes:
    """struct addon_slot with no entry; the zeros replace Apple's unused code."""
    return struct.pack("<16sII", b"PI5 ADDON SLOT 1", ADDON_SLOT_BYTES, 0).ljust(ADDON_SLOT_BYTES, b"\0")


SOURCES = [
    "hevc_engine.cpp",
    "hevc_service.cpp",
    "sdhci_bcm2712.cpp",
    "nvme_bcm2712.cpp",
    "v3d71_hw.cpp",
    "v3d_service.cpp",
    "display_bcm2712.cpp",
    "hdmi_audio_bcm2712.cpp",
    "hdmi_audio_iokit.cpp",
    "eth_rp1_macb.cpp",
    "cam_rp1_csi.cpp",
    "cam_uvc_bridge.cpp",
    "aes_accel.cpp",
]

NATIVE_WIFI_SOURCES = (
    "wifi_native_registry.cpp",
    "wifi_native_boot.cpp",
)


# Persistent xART/EAN store (kernel-keystore): non-virtual AppleNVMeEAN::ean* kernelcache
# functions whose body is replaced by a `b <kext function>` at +4 (after `bti c`, in place of
# `pacibsp`), and data symbols the kext needs.
NVSTORE_REDIRECTS = [
    ("__ZN12AppleNVMeEAN10eanGetSizeEj", "pectin_nv_ean_get_size"),
    ("__ZN12AppleNVMeEAN17eanGetUpdateCountEj", "pectin_nv_ean_get_update_count"),
    ("__ZN12AppleNVMeEAN7eanReadEjPvj", "pectin_nv_ean_read"),
    ("__ZN12AppleNVMeEAN7eanReadEjP18IOMemoryDescriptorj", "pectin_nv_ean_read_md"),
    ("__ZN12AppleNVMeEAN8eanWriteEjPvj", "pectin_nv_ean_write"),
    ("__ZN12AppleNVMeEAN8eanWriteEjP18IOMemoryDescriptorj", "pectin_nv_ean_write_md"),
    ("__ZN12AppleNVMeEAN7eanSwapEjj", "pectin_nv_ean_swap"),
    ("__ZN12AppleNVMeEAN8eanEraseEj", "pectin_nv_ean_erase"),
]
NVSTORE_DATA = [
    ("kpi_nv_gMetaClass_AppleNVMeEAN", "__ZN12AppleNVMeEAN10gMetaClassE"),
]
BTI_C = 0xd503245f
PACIBSP = 0xd503237f


def resolve_nvstore_symbols(kc_ref: Path, synthetic: bool) -> dict[str, int]:
    names = [n for n, _ in NVSTORE_REDIRECTS] + [n for _, n in NVSTORE_DATA]
    if synthetic:
        return {n: 0xfffffe0007100000 + i * 0x100 for i, n in enumerate(names)}
    out = subprocess.check_output(["llvm-nm", "-n", str(kc_ref)], text=True)
    found: dict[str, int] = {}
    wanted = set(names)
    for line in out.splitlines():
        parts = line.split()
        if len(parts) >= 3 and parts[2] in wanted and parts[2] not in found:
            try:
                found[parts[2]] = int(parts[0], 16)
            except ValueError:
                pass
    missing = wanted - found.keys()
    if missing:
        raise SystemExit(f"ERROR: nvstore symbols missing from {kc_ref}: {sorted(missing)}")
    return found


# Software IOAESAccelerator (aes_accel.cpp): IOCryptoAcceleratorFamily symbols the subclass links
# against, the base vtable slots it overrides (each verified to hold the base method), and the
# special-key seed table AppleS8000AESAccelerator::start hands to IOAESAccelerator.
AES_SYMS = [
    ("kpi_aes_ctor", "__ZN16IOAESAcceleratorC2EPK11OSMetaClass"),
    ("kpi_aes_vtable", "__ZTV16IOAESAccelerator"),
    ("kpi_aes_gMetaClass", "__ZN16IOAESAccelerator10gMetaClassE"),
    ("kpi_aes_start", "__ZN16IOAESAccelerator5startEP9IOService"),
    ("kpi_aes_completeAESQuantum", "__ZN16IOAESAccelerator18completeAESQuantumEP23IOAESAcceleratorCommand"),
    ("kpi_aes_encrypt_key", "_aes_encrypt_key"),
    ("kpi_aes_decrypt_key", "_aes_decrypt_key"),
    ("kpi_aes_encrypt_cbc", "_aes_encrypt_cbc"),
    ("kpi_aes_decrypt_cbc", "_aes_decrypt_cbc"),
]
AES_SLOTS = [
    ("kSlotDtorD1_check", "__ZN16IOAESAcceleratorD1Ev", 0),
    ("kSlotDtorD0_check", "__ZN16IOAESAcceleratorD0Ev", 1),
    ("kSlotGetMetaClass_check", "__ZNK16IOAESAccelerator12getMetaClassEv", 7),
    ("kSlotAesIsKeySupported", "__ZN16IOAESAccelerator14isKeySupportedEj", None),
    ("kSlotAesGetSupportedOptions", "__ZN16IOAESAccelerator19getSupportedOptionsEv", None),
    ("kSlotAesPerformAESQuantum", "__ZN16IOAESAccelerator17performAESQuantumEP23IOAESAcceleratorCommand", None),
    ("kSlotAesPerformImmediateAES", "__ZN16IOAESAccelerator19performImmediateAESEP23IOAESAcceleratorCommand", None),
    ("kSlotAesDisableHardwareKey", "__ZN16IOAESAccelerator18disableHardwareKeyEj", None),
]
AES_LAST_SLOT = "__ZN16IOAESAccelerator12_completeAESEP23IOAESAcceleratorCommand"
AES_S8000_START = "__ZN24AppleS8000AESAccelerator5startEP9IOService"


def _decode_adrp(insn: int, pc: int) -> int:
    imm = (((insn >> 5) & 0x7FFFF) << 2) | ((insn >> 29) & 3)
    if imm & (1 << 20):
        imm -= 1 << 21
    return (pc & ~0xFFF) + (imm << 12)


def gen_aes_kpi(build: Path, kc_ref: Path, synthetic: bool) -> None:
    """Writes aes_kpi_addrs.ld and aes_kpi_slots.hpp for aes_accel.cpp (fails the build on any mismatch)."""
    if synthetic:
        addrs = {k: 0xfffffe0007200000 + i * 0x100 for i, (k, _) in enumerate(AES_SYMS)}
        addrs["kpi_aes_seed_table"] = 0xfffffe0007300000
        slots = {"kSlotAesIsKeySupported": 275, "kSlotAesGetSupportedOptions": 276,
                 "kSlotAesPerformAESQuantum": 277, "kSlotAesPerformImmediateAES": 279,
                 "kSlotAesDisableHardwareKey": 280}
        nslots, seeds = 285, 13
    else:
        syms, addr2sym = bindings.load_symbols(kc_ref)
        raw = kc_ref.read_bytes()
        vb = bindings.VIRT_BASE
        need = [n for _, n in AES_SYMS] + [n for _, n, _ in AES_SLOTS] + [AES_LAST_SLOT, AES_S8000_START]
        missing = [n for n in need if n not in syms]
        if missing:
            raise SystemExit(f"ERROR: AES symbols missing from {kc_ref}: {missing}")
        addrs = {k: syms[n] for k, n in AES_SYMS}
        vt = bindings.vtable_slots(raw, syms["__ZTV16IOAESAccelerator"])
        slots = {}
        for const, name, expect in AES_SLOTS:
            idx = [i for i, v in enumerate(vt) if v == syms[name]]
            if len(idx) != 1 or (expect is not None and idx[0] != expect):
                raise SystemExit(f"ERROR: AES vtable: {name} at slots {idx}, expected {expect}")
            if expect is None:
                slots[const] = idx[0]
        last = [i for i, v in enumerate(vt) if v == syms[AES_LAST_SLOT]]
        if not last or last[0] != len(vt) - 1:
            raise SystemExit(f"ERROR: AES vtable: {AES_LAST_SLOT} is not the last slot ({last}, {len(vt)})")
        nslots = len(vt)
        # Seed table: AppleS8000AESAccelerator::start does `adrp xN; add xN,xN,#lo; str xN,[x20,#152]`
        # and `movi v0.2s,#count; str d0,[x20,#160]` before calling IOAESAccelerator::start.
        st = syms[AES_S8000_START]
        words = [struct.unpack_from("<I", raw, st - vb + 4 * i)[0] for i in range(0x300)]
        table = seeds = None
        for i, w in enumerate(words):
            if (w & 0xFFFFFFE0) == 0xF9004E80 and i >= 2:  # str xN, [x20, #152]
                rn = w & 0x1F
                add, adrp = words[i - 1], words[i - 2]
                if (add & 0xFFC003FF) == (0x91000000 | (rn << 5) | rn) and (adrp & 0x9F00001F) == (0x90000000 | rn):
                    table = _decode_adrp(adrp, st + 4 * (i - 2)) + ((add >> 10) & 0xFFF)
            if w == 0xFD005280 and i >= 1 and (words[i - 1] & 0xFFF8FC1F) == 0x0F000400:  # movi v0.2s; str d0,[x20,#160]
                mv = words[i - 1]
                seeds = (((mv >> 16) & 7) << 5) | ((mv >> 5) & 0x1F)
        if table is None or not seeds:
            raise SystemExit("ERROR: AES: special-key seed table not found in AppleS8000AESAccelerator::start")
        for j in range(seeds):
            h, hw = struct.unpack_from("<II", raw, table - vb + 24 * j)
            if not (0x834 <= h <= 0xBB7 and hw in (0x7D0, 0x3E8, 0x3E9)):
                raise SystemExit(f"ERROR: AES: seed entry {j} looks wrong (handle {h:#x}, hw key {hw:#x})")
        addrs["kpi_aes_seed_table"] = table
        print(f"[pectin:kext] AES: IOAESAccelerator vtable {nslots} slots, overrides "
              + ", ".join(f"{k}={v}" for k, v in slots.items())
              + f"; {seeds} special-key seeds @ {table:#x}")
    (build / "aes_kpi_addrs.ld").write_text("".join(f"{k} = {v:#x};\n" for k, v in addrs.items()))
    (build / "aes_kpi_slots.hpp").write_text(
        "#pragma once\n/* Auto-generated by kernel/interfaces/build.py (gen_aes_kpi) -- DO NOT EDIT */\n"
        "#include <stdint.h>\n\nnamespace pectin::kpi {\n"
        f"inline constexpr uint32_t kVtableSlotsIOAESAccelerator = {nslots}u;\n"
        + "".join(f"inline constexpr uint32_t {k} = {v}u;\n" for k, v in slots.items())
        + f"inline constexpr uint32_t kAesSeedCount = {seeds}u;\n"
        "}  // namespace pectin::kpi\n")


def gen_pwrbtn_kpi(build: Path, kc_ref: Path, synthetic: bool) -> dict[str, int]:
    """Supply the existing symbol and vtable readers to the host generator."""
    command = [build_host_tool("tools-kernel-pack"), "power-button"]
    if synthetic:
        mode = ["--synthetic"]
        data = None
    else:
        mode = ["--reference", kc_ref]
        query = subprocess.check_output([*command, "--inputs"], text=True)
        required, optional, tables = [row.split() for row in query.splitlines()]
        symbols, _ = bindings.load_symbols(kc_ref)
        raw = kc_ref.read_bytes()
        values = [str(symbols.get(name, "-")) for name in required]
        rows = [" ".join(values)]
        # Let the generator report missing symbols before looking up either table.
        if "-" not in values:
            rows.append(" ".join(str(symbols.get(name, "-")) for name in optional))
            for name in tables:
                entries = bindings.vtable_slots(raw, symbols[name])
                rows.append(" ".join(map(str, entries)))
        data = ("\n".join(rows) + "\n").encode()
    result = subprocess.run([*command, *mode], input=data, capture_output=True)
    if result.returncode:
        message = result.stderr.decode().rstrip("\n")
        # Preserve the original distinction between a short table and a mismatched slot.
        if message == "list index out of range":
            raise IndexError(message)
        raise SystemExit(message or result.returncode)
    progress, addresses, rows = result.stdout.split(b"\0")
    if progress:
        print(progress.decode())
    (build / "pwrbtn_kpi_addrs.ld").write_bytes(addresses)
    return {key: int(slot) for key, slot in (line.split() for line in rows.decode().splitlines())}


# Preserve the method order consumed by each startup owner. Use exactly
# the profile checked by bindings.py for both synthetic and device links.
STARTUP_TABLES = {
    "clock": ("kVtableSlotsIOService", "kSlotConfigureReport", "kSlotUpdateReport"),
    "smc": (
        "kVtableSlotsIOService", "kSlotDtorD1", "kSlotDtorD0", "kSlotGetMetaClass",
        "kSlotMatchPropertyTableScore", "kSlotMatchPropertyTable", "kSlotNewUserClient5", "kSlotNewUserClient4",
    ),
    "apple_smc": ("kVtableSlotsAppleSMC",),
    "hid": (
        "kVtableSlotsIOHIDEventService", "kSlotDtorD1", "kSlotDtorD0", "kSlotGetMetaClass",
        "kSlotPwrGetWorkLoop", "kSlotPwrHandleStart", "kSlotPwrGetPrimaryUsagePage",
        "kSlotPwrGetPrimaryUsage", "kSlotPwrCopyEvent",
    ),
    "ean": (
        "kVtableSlotsIOService", "kSlotDtorD1", "kSlotDtorD0", "kSlotFree", "kSlotGetMetaClass",
    ),
    "pci": (
        "kVtableSlotsIOService", "kSlotDtorD1", "kSlotDtorD0", "kSlotGetMetaClass",
        "kSlotMatchPropertyTableScore", "kSlotMatchPropertyTable",
    ),
    "rtc": (
        "kVtableSlotsIORTC", "kSlotDtorD0", "kSlotDtorD1", "kSlotGetMetaClass",
        "kSlotRtcGetGMTTimeOfDay", "kSlotRtcSetGMTTimeOfDay", "kSlotRtcGetUTCTimeOfDay",
        "kSlotRtcSetUTCTimeOfDay", "kSlotRtcSetAlarmEnable",
    ),
    "nvram": (
        "kVtableSlotsIONVRAMController", "kSlotDtorD0", "kSlotDtorD1", "kSlotGetMetaClass",
        "kSlotNvramSync", "kSlotNvramRead", "kSlotNvramWrite",
    ),
    "serial": (
        "kVtableSlotsIORS232SerialStreamSync", "kSlotGetMetaClass", "kSlotFree", "kSlotSerAttach",
        "kSlotSerAcquirePort", "kSlotSerReleasePort", "kSlotSerSetState", "kSlotSerGetState",
        "kSlotSerWatchState", "kSlotSerNextEvent", "kSlotSerExecuteEvent", "kSlotSerRequestEvent",
        "kSlotSerEnqueueEvent", "kSlotSerDequeueEvent", "kSlotSerEnqueueData", "kSlotSerDequeueData",
    ),
    "header": (
        "kVtableSlotsIOService", "kSlotGetMetaClass", "kSlotNewUserClient5", "kSlotNewUserClient4",
    ),
    "user_client": (
        "kVtableSlotsIOUserClient", "kSlotDtorD0", "kSlotDtorD1", "kSlotGetMetaClass",
        "kSlotUCClientClose", "kSlotUCExternalMethod",
    ),
}


def startup_tables(hid_slots: dict[str, int]) -> str:
    values = bindings.constants(bindings.PROFILE["tables"]) | hid_slots
    if values["kSlotMetaClassAlloc"] != 21 or values["kVtableSlotsOSMetaClass"] != 30:
        raise ValueError("Unexpected startup OSMetaClass layout")
    if values["kSlotMdGetLength"] != 62 or values["kSlotMdGetPhysicalSegment"] != 43:
        raise ValueError("Unexpected USB descriptor method slots")
    lines = [". = ALIGN(4);"]
    if values["kSlotConfigureReport"] == values["kSlotUpdateReport"]:
        raise ValueError("CPU report slots must be distinct")
    lengths = {
        "clock": 3, "hid": 9, "smc": 8, "apple_smc": 1, "ean": 5, "pci": 6,
        "rtc": 9, "nvram": 7, "serial": 16, "header": 4, "user_client": 6,
    }
    for name, fields in STARTUP_TABLES.items():
        slots = [values[field] for field in fields]
        if len(slots) != lengths[name] or any(index >= slots[0] for index in slots[1:]):
            raise ValueError(f"Invalid {name} startup method list")
        lines.append(f"pectin_startup_{name} = .;")
        lines.append(" ".join(f"LONG({value})" for value in slots))
    return "\n    ".join(lines)


def link_rust_object(archive: Path, exports: list[str], obj: Path) -> None:
    command = ["ld.lld", "-r", "--gc-sections"]
    for symbol in exports:
        command.extend(["-u", symbol])
    subprocess.run([*command, archive.resolve(strict=True), "-o", obj], check=True)


# The two registration wrappers keep the names declared in darwin_abi.hpp.
# Check each direct XNU import against its owning archive before the
# release-specific final linker script resolves the kernel addresses.
REGISTRATION_WRAPPERS = {"kpi_OSMetaClass_preModLoad", "kpi_OSMetaClass_postModLoad"}
IOKIT_IMPORTS = frozenset({
    "kpi_IOLog",
    "kpi_IORecursiveLockLock",
    "kpi_IORecursiveLockUnlock",
    "kpi_OSKext_sKextLock",
    "kpi_OSMetaClass_preModLoad_raw",
    "kpi_OSMetaClass_postModLoad_raw",
})
# PCIe2 windows, MSI-X and the built-in service from platform/bcm2712/rp1.cpp.
RP1_IMPORTS = IOKIT_IMPORTS | frozenset({
    "kpi_IOLockAlloc",
    "kpi_IOLockFree",
    "kpi_IOLockLock",
    "kpi_IOLockUnlock",
    "kpi_IOMallocData",
    "kpi_IORegistryEntry_setName",
    "kpi_IORegistryEntry_setPropBool",
    "kpi_IORegistryEntry_setPropObj",
    "kpi_IORegistryEntry_setPropStr",
    "kpi_IORegistryEntry_setPropU64",
    "kpi_IOService_attach",
    "kpi_IOService_ctor",
    "kpi_IOService_getResourceService",
    "kpi_IOService_init",
    "kpi_IOService_registerService",
    "kpi_IOService_start",
    "kpi_OSData_withBytes",
    "kpi_OSDictionary_getObject",
    "kpi_OSKextLoadKextWithIdentifier",
    "kpi_OSMetaClass_ctor",
    "kpi_OSMetaClass_instanceConstructed",
    "kpi_OSObject_release",
    "kpi_gMetaClass_IOPCIDevice",
    "kpi_ml_io_map",
    "kpi_vtable_IOService",
    "kpi_vtable_OSMetaClass",
})
# Early en0 registration and link properties from drivers/ethernet/registry.cpp.
ETHERNET_IMPORTS = IOKIT_IMPORTS | frozenset({
    "kpi_IOEthernetInterface_ctor",
    "kpi_IOMallocData",
    "kpi_IORegistryEntry_setName",
    "kpi_IORegistryEntry_setPropBool",
    "kpi_IORegistryEntry_setPropObj",
    "kpi_IORegistryEntry_setPropStr",
    "kpi_IORegistryEntry_setPropU64",
    "kpi_IOService_attach",
    "kpi_IOService_ctor",
    "kpi_IOService_init",
    "kpi_IOService_registerService",
    "kpi_IOService_start",
    "kpi_OSData_withBytes",
    "kpi_OSDictionary_setObject",
    "kpi_OSDictionary_withCapacity",
    "kpi_OSKextLoadKextWithIdentifier",
    "kpi_OSMetaClass_ctor",
    "kpi_OSMetaClass_instanceConstructed",
    "kpi_OSNumber_withNumber",
    "kpi_OSObject_release",
    "kpi_gMetaClass_IOEthernetInterface",
    "kpi_gMetaClass_IOService",
    "kpi_vtable_IOEthernetInterface",
    "kpi_vtable_IOService",
    "kpi_vtable_OSMetaClass",
})
# These calls moved from v3d_service.cpp with client and service construction.
GPU_IMPORTS = frozenset({
    "kpi_IOLockLock",
    "kpi_IOLockUnlock",
    "kpi_IOMallocData",
    "kpi_IOService_attach",
    "kpi_IOService_start",
    "kpi_IOUserClient_ctor",
    "kpi_IOUserClient_initWithTask4",
    "kpi_OSMetaClass_instanceConstructed",
    "kpi_OSObject_release",
})
SMC_IMPORTS = IOKIT_IMPORTS | frozenset({
    "kpi_IOFreeData",
    "kpi_IOMallocData",
    "kpi_IORegistryEntry_setName",
    "kpi_IORegistryEntry_setPropBool",
    "kpi_IORegistryEntry_setPropStr",
    "kpi_IORegistryEntry_setPropU64",
    "kpi_IOService_attach",
    "kpi_IOService_ctor",
    "kpi_IOService_getResourceService",
    "kpi_IOService_init",
    "kpi_IOService_registerService",
    "kpi_IOService_start",
    "kpi_IOService_terminate",
    "kpi_IOUserClient_ctor",
    "kpi_IOUserClient_initWithTask4",
    "kpi_OSDictionary_getObject",
    "kpi_OSKextLoadKextWithIdentifier",
    "kpi_OSMetaClass_ctor",
    "kpi_OSMetaClass_getClassSize",
    "kpi_OSMetaClass_instanceConstructed",
    "kpi_OSObject_release",
    "kpi_gMetaClass_AppleSMC",
    "kpi_gMetaClass_IOService",
    "kpi_gMetaClass_IOUserClient",
    "kpi_mach_absolute_time",
    "kpi_pwrbtn_IOHIDEventService_ctor",
    "kpi_pwrbtn_IOHIDEventService_handleStart",
    "kpi_pwrbtn_IOHIDEventService_init",
    "kpi_pwrbtn_IOHIDEventService_start",
    "kpi_pwrbtn_IOHIDEvent_temperatureEvent",
    "kpi_pwrbtn_IOWorkLoop_workLoop",
    "kpi_pwrbtn_gMetaClass_IOHIDEventService",
    "kpi_pwrbtn_vtable_IOHIDEventService",
    "kpi_vtable_IOService",
    "kpi_vtable_IOUserClient",
    "kpi_vtable_OSMetaClass",
    "_ZN6pectin4nvme9is_onlineEv",
    "_ZN6pectin4nvme23read_temperature_millicEPj",
})
BUTTON_IMPORTS = IOKIT_IMPORTS | frozenset({
    "kpi_IOBSDRegistryEntryForDeviceTree",
    "kpi_IOMallocData",
    "kpi_IORegistryEntry_setName",
    "kpi_IORegistryEntry_setPropBool",
    "kpi_IORegistryEntry_setPropStr",
    "kpi_IORegistryEntry_setPropU64",
    "kpi_IOService_attach",
    "kpi_IOService_enableInterrupt",
    "kpi_IOService_getResourceService",
    "kpi_IOService_registerInterrupt",
    "kpi_IOService_unregisterInterrupt",
    "kpi_IOTimerEventSource_create",
    "kpi_IOTimerEventSource_setTimeoutMS",
    "kpi_IOWorkLoop_addEventSource",
    "kpi_OSKextLoadKextWithIdentifier",
    "kpi_OSMetaClassBase_metaCast",
    "kpi_OSMetaClass_ctor",
    "kpi_OSMetaClass_getClassSize",
    "kpi_OSMetaClass_instanceConstructed",
    "kpi_OSObject_release",
    "kpi_PE_parse_boot_argn",
    "kpi_absolutetime_to_nanoseconds",
    "kpi_clock_get_uptime",
    "kpi_mach_absolute_time",
    "kpi_ml_io_map",
    "kpi_nanoseconds_to_absolutetime",
    "kpi_pwrbtn_IOHIDEventService_ctor",
    "kpi_pwrbtn_IOHIDEventService_dispatchEvent",
    "kpi_pwrbtn_IOHIDEventService_handleStart",
    "kpi_pwrbtn_IOHIDEventService_init",
    "kpi_pwrbtn_IOHIDEventService_start",
    "kpi_pwrbtn_IOHIDEvent_getIntegerValue",
    "kpi_pwrbtn_IOHIDEvent_keyboardEvent",
    "kpi_pwrbtn_IOWorkLoop_workLoop",
    "kpi_pwrbtn_gMetaClass_IOHIDEventService",
    "kpi_pwrbtn_vtable_IOHIDEventService",
    "kpi_vtable_OSMetaClass",
})
# ACT worker, power rail publication and the CPU clock service from cpu_report.cpp.
POWER_IMPORTS = frozenset({
    "kpi_IOCreateThread",
    "kpi_IOFreeData",
    "kpi_IOMallocData",
    "kpi_IORegistryEntry_fromPath",
    "kpi_IORegistryEntry_getPlane",
    "kpi_IORegistryEntry_setName",
    "kpi_IORegistryEntry_setPropBool",
    "kpi_IORegistryEntry_setPropObj",
    "kpi_IORegistryEntry_setPropStr",
    "kpi_IORegistryEntry_setPropU64",
    "kpi_IOReportLegend_addReporterLegend",
    "kpi_IOReporter_addChannel",
    "kpi_IOReporter_configureReport",
    "kpi_IOReporter_updateReport",
    "kpi_IOService_alloc",
    "kpi_IOService_attach",
    "kpi_IOService_detach",
    "kpi_IOService_getPlatform",
    "kpi_IOService_init",
    "kpi_IOService_registerService",
    "kpi_IOService_start",
    "kpi_IOSimpleLockAlloc",
    "kpi_IOSleep",
    "kpi_IOStateReporter_setChannelState",
    "kpi_IOStateReporter_with",
    "kpi_OSData_withBytes",
    "kpi_OSDictionary_setObject",
    "kpi_OSDictionary_withCapacity",
    "kpi_OSNumber_withNumber",
    "kpi_OSObject_release",
    "kpi_PE_parse_boot_argn",
    "kpi_cpu_to_processor",
    "kpi_gMetaClass_IOService",
    "kpi_hz",
    "kpi_kernel_sysctlbyname",
    "kpi_ml_get_cpu_count",
    "kpi_processor_info",
    "kpi_vtable_IOService",
})
# Fan worker and GPU reporting imports from fan_rp1.cpp and v3d_service.cpp.
SENSOR_IMPORTS = frozenset({
    "kpi_IOCreateThread",
    "kpi_IOLockAlloc",
    "kpi_IOLockLock",
    "kpi_IOLockUnlock",
    "kpi_IORegistryEntry_setPropBool",
    "kpi_IORegistryEntry_setPropObj",
    "kpi_IORegistryEntry_setPropStr",
    "kpi_IORegistryEntry_setPropU64",
    "kpi_IOService_getPlatform",
    "kpi_IOSleep",
    "kpi_OSArray_setObject",
    "kpi_OSArray_withCapacity",
    "kpi_OSDictionary_setObject",
    "kpi_OSDictionary_withCapacity",
    "kpi_OSNumber_withNumber",
    "kpi_OSObject_release",
    "kpi_OSObject_retain",
    "kpi_OSString_withCString",
    "kpi_PE_parse_boot_argn",
    "kpi_absolutetime_to_nanoseconds",
    "kpi_clock_get_uptime",
    "kpi_kauth_getuid",
    "kpi_ml_io_map",
})
# Synchronous Apple block storage calls from driver-storage, linked through the EAN owner.
STORAGE_TRANSFER_IMPORTS = frozenset({
    "kpi_IOBlockStorageDriver_synchronize",
    "kpi_IOBufferMemoryDescriptor_getBytesNoCopy",
    "kpi_IOBufferMemoryDescriptor_withOptions",
    "kpi_IOGeneralMemoryDescriptor_complete",
    "kpi_IOGeneralMemoryDescriptor_prepare",
    "kpi_IOService_isInactive",
    "kpi_IOStorage_read",
    "kpi_IOStorage_write",
})
STORAGE_IMPORTS = STORAGE_TRANSFER_IMPORTS | frozenset({
    "kpi_IORegistryEntry_copyParentEntry",
    "kpi_IORegistryEntry_copyProperty",
    "kpi_OSMetaClassBase_metaCast",
    "kpi_OSNumber_unsigned64BitValue",
    "kpi_OSObject_release",
    "kpi_OSObject_retain",
    "kpi_gIOServicePlane",
})
# The controller calls the startup store and shares Rust class registration.
NVRAM_IMPORTS = IOKIT_IMPORTS | STORAGE_TRANSFER_IMPORTS | frozenset({
    "kpi_IOLockFree",
    "kpi_IOLockSleepDeadline",
    "kpi_IOLockWakeup",
    "kpi_IOMemoryDescriptor_readBytes",
    "kpi_absolutetime_to_nanoseconds",
    "kpi_clock_get_uptime",
    "kpi_mach_absolute_time",
    "kpi_nanoseconds_to_absolutetime",
    "pectin_storage_nvme_sync", "pectin_storage_nvme_write",
    "pectin_storage_sd_sync", "pectin_storage_sd_write",
    "kpi_IOBSDRegistryEntryForDeviceTree",
    "kpi_IOFreeData",
    "kpi_IOLockAlloc",
    "kpi_IOLockLock",
    "kpi_IOLockUnlock",
    "kpi_IOMallocData",
    "kpi_IONVRAMController_ctor",
    "kpi_IONVRAMController_registerService",
    "kpi_IORegistryEntry_copyProperty",
    "kpi_IORegistryEntry_setName",
    "kpi_IORegistryEntry_setPropStr",
    "kpi_IOService_attach",
    "kpi_IOService_getResourceService",
    "kpi_IOService_init",
    "kpi_IOService_start",
    "kpi_OSData_getBytesNoCopy",
    "kpi_OSData_getLength",
    "kpi_OSMetaClassBase_metaCast",
    "kpi_OSMetaClass_ctor",
    "kpi_OSMetaClass_instanceConstructed",
    "kpi_OSObject_release",
    "kpi_gMetaClass_IONVRAMController",
    "kpi_vtable_IONVRAMController",
    "kpi_vtable_OSMetaClass",
})
# IORTC service, calendar and battery from rtc_bcm2712.cpp.
RTC_IMPORTS = IOKIT_IMPORTS | frozenset({
    "kpi_IOFreeData",
    "kpi_IOLockAlloc",
    "kpi_IOLockLock",
    "kpi_IOLockUnlock",
    "kpi_IOMallocData",
    "kpi_IORTC_ctor",
    "kpi_IORegistryEntry_setName",
    "kpi_IORegistryEntry_setPropBool",
    "kpi_IORegistryEntry_setPropStr",
    "kpi_IORegistryEntry_setPropU64",
    "kpi_IOService_attach",
    "kpi_IOService_copyMatchingService",
    "kpi_IOService_getResourceService",
    "kpi_IOService_init",
    "kpi_IOService_publishResource",
    "kpi_IOService_registerService",
    "kpi_IOService_serviceMatching",
    "kpi_IOService_start",
    "kpi_IOService_terminate",
    "kpi_OSMetaClass_ctor",
    "kpi_OSMetaClass_instanceConstructed",
    "kpi_OSObject_release",
    "kpi_PE_parse_boot_argn",
    "kpi_absolutetime_to_nanoseconds",
    "kpi_clock_get_uptime",
    "kpi_clock_initialize_calendar",
    "kpi_gMetaClass_IORTC",
    "kpi_kernel_sysctlbyname",
    "kpi_mach_absolute_time",
    "kpi_mach_continuous_time",
    "kpi_pl031_sysctl_monotonicclock",
    "kpi_pl031_sysctl_monotonicclock_usecs",
    "kpi_sysctl__kern_children",
    "kpi_sysctl_handle_opaque",
    "kpi_sysctl_handle_quad",
    "kpi_sysctl_register_oid",
    "kpi_sysctl_unregister_oid",
    "kpi_vtable_IORTC",
    "kpi_vtable_OSMetaClass",
})
# Header interrupt routing and RP1 UARTs. PL011 shares the registration
# lock with the other IOKit owners and has no driver logging calls.
HEADER_IRQ_IMPORTS = frozenset({
    "kpi_IOLockAlloc",
    "kpi_IOLockFree",
    "kpi_IOLockLock",
    "kpi_IOLockUnlock",
    "kpi_IOService_disableInterrupt",
    "kpi_IOService_enableInterrupt",
    "kpi_IOService_registerInterrupt",
    "kpi_IOService_unregisterInterrupt",
})
GPIO_IMPORTS = HEADER_IRQ_IMPORTS | (IOKIT_IMPORTS - {"kpi_IOLog"}) | frozenset({
    "kpi_IOBSDRegistryEntryForDeviceTree",
    "kpi_IOFreeData",
    "kpi_IOMallocData",
    "kpi_IORegistryEntry_copyProperty",
    "kpi_IORegistryEntry_setName",
    "kpi_IORegistryEntry_setPropBool",
    "kpi_IORegistryEntry_setPropStr",
    "kpi_IORegistryEntry_setPropU64",
    "kpi_IOService_attach",
    "kpi_IOService_ctor",
    "kpi_IOService_detach",
    "kpi_IOService_init",
    "kpi_IOService_registerService",
    "kpi_IOService_start",
    "kpi_IOService_terminate",
    "kpi_IOSimpleLockAlloc",
    "kpi_IOSimpleLockLock",
    "kpi_IOSimpleLockUnlock",
    "kpi_IOUserClient_clientHasPrivilege",
    "kpi_IOUserClient_ctor",
    "kpi_IOUserClient_initWithTask4",
    "kpi_OSData_getBytesNoCopy",
    "kpi_OSData_getLength",
    "kpi_OSMetaClassBase_metaCast",
    "kpi_OSMetaClass_ctor",
    "kpi_OSMetaClass_getClassSize",
    "kpi_OSMetaClass_instanceConstructed",
    "kpi_OSObject_release",
    "kpi_absolutetime_to_nanoseconds",
    "kpi_assert_wait_deadline",
    "kpi_clock_get_uptime",
    "kpi_gMetaClass_IOService",
    "kpi_gMetaClass_IOUserClient",
    "kpi_kauth_getuid",
    "kpi_ml_io_map",
    "kpi_ml_set_interrupts_enabled",
    "kpi_nanoseconds_to_absolutetime",
    "kpi_thread_block",
    "kpi_thread_wakeup_prim",
    "kpi_vtable_IOService",
    "kpi_vtable_IOUserClient",
    "kpi_vtable_OSMetaClass",
})
SERIAL_IMPORTS = HEADER_IRQ_IMPORTS | (IOKIT_IMPORTS - {"kpi_IOLog"}) | frozenset({
    "kpi_IOFreeData",
    "kpi_IOMallocData",
    "kpi_IORS232SerialStreamSync_ctor",
    "kpi_IORegistryEntry_setName",
    "kpi_IORegistryEntry_setPropStr",
    "kpi_IORegistryEntry_setPropU64",
    "kpi_IOService_attach",
    "kpi_IOService_init",
    "kpi_IOService_registerService",
    "kpi_IOSimpleLockAlloc",
    "kpi_IOSimpleLockFree",
    "kpi_IOSimpleLockLock",
    "kpi_IOSimpleLockUnlock",
    "kpi_IOSleep",
    "kpi_OSMetaClass_ctor",
    "kpi_OSMetaClass_getClassSize",
    "kpi_OSMetaClass_instanceConstructed",
    "kpi_assert_wait_deadline",
    "kpi_clock_get_uptime",
    "kpi_gMetaClass_IORS232SerialStreamSync",
    "kpi_ml_io_map",
    "kpi_ml_set_interrupts_enabled",
    "kpi_nanoseconds_to_absolutetime",
    "kpi_thread_block",
    "kpi_thread_wakeup_prim",
    "kpi_vtable_IORS232SerialStreamSync",
    "kpi_vtable_OSMetaClass",
})
# CYW43455 cold start, UARTA and IOSerialFamily from bluetooth_cyw43455.cpp.
BLUETOOTH_IMPORTS = IOKIT_IMPORTS | frozenset({
    "kpi_IOBSDRegistryEntryForDeviceTree",
    "kpi_IOCreateThread",
    "kpi_IOLockAlloc",
    "kpi_IOLockLock",
    "kpi_IOLockSleep",
    "kpi_IOLockSleepDeadline",
    "kpi_IOLockUnlock",
    "kpi_IOLockWakeup",
    "kpi_IOMallocData",
    "kpi_IORS232SerialStreamSync_ctor",
    "kpi_IORegistryEntry_copyProperty",
    "kpi_IORegistryEntry_setName",
    "kpi_IORegistryEntry_setPropStr",
    "kpi_IORegistryEntry_setPropU64",
    "kpi_IOService_attach",
    "kpi_IOService_enableInterrupt",
    "kpi_IOService_getResourceService",
    "kpi_IOService_init",
    "kpi_IOService_registerInterrupt",
    "kpi_IOService_registerService",
    "kpi_IOService_unregisterInterrupt",
    "kpi_IOSimpleLockAlloc",
    "kpi_IOSimpleLockLock",
    "kpi_IOSimpleLockUnlock",
    "kpi_IOSleep",
    "kpi_OSData_getBytesNoCopy",
    "kpi_OSData_getLength",
    "kpi_OSMetaClassBase_metaCast",
    "kpi_OSMetaClass_ctor",
    "kpi_OSMetaClass_instanceConstructed",
    "kpi_OSObject_release",
    "kpi_absolutetime_to_nanoseconds",
    "kpi_assert_wait_deadline",
    "kpi_clock_get_uptime",
    "kpi_gMetaClass_IORS232SerialStreamSync",
    "kpi_ml_io_map",
    "kpi_ml_set_interrupts_enabled",
    "kpi_nanoseconds_to_absolutetime",
    "kpi_proc_selfname",
    "kpi_thread_block",
    "kpi_thread_wakeup_prim",
    "kpi_vtable_IORS232SerialStreamSync",
    "kpi_vtable_OSMetaClass",
})
# The diagnostic and native stations share the /chosen handoff and SDIO2 controller.
WIFI_BOOT_IMPORTS = frozenset({
    "kpi_PE_parse_boot_argn",
    "kpi_IOBSDRegistryEntryForDeviceTree",
    "kpi_IOFreeData",
    "kpi_IOLockLock",
    "kpi_IOLockUnlock",
    "kpi_IOLog",
    "kpi_IOMallocData",
    "kpi_IORegistryEntry_copyProperty",
    "kpi_IOService_disableInterrupt",
    "kpi_IOService_enableInterrupt",
    "kpi_IOService_registerInterrupt",
    "kpi_IOService_unregisterInterrupt",
    "kpi_IOSimpleLockAlloc",
    "kpi_IOSimpleLockFree",
    "kpi_IOSimpleLockLock",
    "kpi_IOSimpleLockUnlock",
    "kpi_IOSleep",
    "kpi_OSData_getBytesNoCopy",
    "kpi_OSData_getLength",
    "kpi_OSMetaClassBase_metaCast",
    "kpi_OSObject_release",
    "kpi_absolutetime_to_nanoseconds",
    "kpi_assert_wait_deadline",
    "kpi_clock_get_uptime",
    "kpi_ml_io_map",
    "kpi_ml_set_interrupts_enabled",
    "kpi_nanoseconds_to_absolutetime",
    "kpi_thread_block",
    "kpi_thread_wakeup_prim",
})
# Diagnostic BSD interface and request handling, in addition to the boot imports.
WIFI_DEBUG_IMPORTS = frozenset({
    "kpi_IOCreateThread",
    "kpi_IOExitThread",
    "kpi_IOLockAlloc",
    "kpi_IOLockFree",
    "kpi_IOLockSleepDeadline",
    "kpi_IOLockWakeup",
    "kpi_bpfattach",
    "kpi_ether_add_proto",
    "kpi_ether_check_multi",
    "kpi_ether_del_proto",
    "kpi_ether_demux",
    "kpi_ether_frameout",
    "kpi_ether_ioctl",
    "kpi_ifnet_allocate",
    "kpi_ifnet_attach",
    "kpi_ifnet_event",
    "kpi_ifnet_flags",
    "kpi_ifnet_input_extended",
    "kpi_ifnet_release",
    "kpi_ifnet_set_addrlen",
    "kpi_ifnet_set_flags",
    "kpi_ifnet_set_hdrlen",
    "kpi_ifnet_set_mtu",
    "kpi_ifnet_softc",
    "kpi_ifnet_stat_increment_out",
    "kpi_kauth_getuid",
    "kpi_mbuf_allocpacket",
    "kpi_mbuf_copydata",
    "kpi_mbuf_data",
    "kpi_mbuf_freem",
    "kpi_mbuf_pkthdr_len",
    "kpi_mbuf_pkthdr_setheader",
    "kpi_mbuf_pkthdr_setlen",
    "kpi_mbuf_pkthdr_setrcvif",
    "kpi_mbuf_setdata",
})
# Native 26B131 Wi-Fi uses the stock WCL work-loop gate to post messages.
WCL_IMPORTS = frozenset({
    "kpi_IO80211Controller_postMessage",
    "native_CommandGate_runAction",
})
# The diagnostic image has no Skywalk receiver. Its synthetic archive
# audit also reaches the TX entry points retained for native C++ callers.
SKYWALK_TX_IMPORTS = frozenset({
    "kpi_SkywalkBuffer_getBufferSize",
    "kpi_SkywalkBuffer_getDataLength",
    "kpi_SkywalkBuffer_getDataOffset",
    "kpi_SkywalkBuffer_getMemorySegment",
    "kpi_SkywalkBuffer_getMemorySegmentOffset",
    "kpi_SkywalkMemorySegment_getVirtualAddress",
    "kpi_SkywalkPacket_getPacketBufferCount",
    "kpi_SkywalkPacket_getPacketBuffers",
    "kpi_SkywalkTxQueue_completePackets",
    "kpi_SkywalkTxQueue_enqueuePackets",
})
SKYWALK_RX_IMPORTS = frozenset({
    "kpi_SkywalkPacket_prepare",
    "kpi_SkywalkPacket_setDataOffsetAndLength",
    "kpi_SkywalkPool_allocatePacket",
    "kpi_SkywalkPool_deallocatePacket",
    "kpi_SkywalkRxQueue_enqueuePackets",
})
# Every archive sending property requests uses the same mailbox state.
# Audit the direct Rust transport in each owner, including its wait path.
MAILBOX_IO_IMPORTS = frozenset({
    "kpi_IOLockLock",
    "kpi_IOLockUnlock",
    "kpi_IOLog",
    "kpi_IOSimpleLockLock",
    "kpi_IOSimpleLockUnlock",
    "kpi_absolutetime_to_nanoseconds",
    "kpi_assert_wait_deadline",
    "kpi_clock_get_uptime",
    "kpi_mach_absolute_time",
    "kpi_ml_set_interrupts_enabled",
    "kpi_nanoseconds_to_absolutetime",
    "kpi_thread_block",
})
MAILBOX_PREPARE_IMPORTS = frozenset({
    "kpi_IOLockAlloc",
    "kpi_IOLockFree",
    "kpi_ml_io_map",
})
MAILBOX_IRQ_IMPORTS = frozenset({
    "kpi_IOBSDRegistryEntryForDeviceTree",
    "kpi_IOService_enableInterrupt",
    "kpi_IOService_registerInterrupt",
    "kpi_IOService_unregisterInterrupt",
    "kpi_IOSimpleLockAlloc",
    "kpi_OSMetaClassBase_metaCast",
    "kpi_OSObject_release",
    "kpi_thread_wakeup_prim",
})
# USB is called by XNU before the Rust startup sequence can run.
USB_ENTRIES = (
    {p.hook for p in apple_usb.BRANCH_PATCHES}
    | {p.wrapper for p in apple_usb.GOT_PATCHES}
    | {"pectin_apple_usb_msi_frame"}
)

KERNEL_IMPORTS = {
    "driver-usb": frozenset({
        "kpi_AppleUSBHostDMABufferMemoryDescriptor_getPhysicalSegment",
        "kpi_AppleUSBHostDMABufferMemoryDescriptor_inTaskWithOptions",
        "kpi_AppleUSBXHCIPCI_start",
        "kpi_AppleUSBXHCI_interruptOccurred",
        "kpi_AppleVirtualPlatformPCIEInterruptResolver_setDeviceInterrupts",
        "kpi_IOBSDRegistryEntryForDeviceTree",
        "kpi_IOBufferMemoryDescriptor_getBytesNoCopy",
        "kpi_IODMACommand_OutputHost64",
        "kpi_IODMACommand_complete",
        "kpi_IODMACommand_prepare",
        "kpi_IODMACommand_setSpecification",
        "kpi_IODelay",
        "kpi_IOFreeData",
        "kpi_IOLockAlloc",
        "kpi_IOLockFree",
        "kpi_IOLockLock",
        "kpi_IOLockUnlock",
        "kpi_IOLog",
        "kpi_IOMallocData",
        "kpi_IOMemoryDescriptor_getPhysicalAddress",
        "kpi_IOMemoryDescriptor_map",
        "kpi_IOMemoryDescriptor_performOperation",
        "kpi_IOMemoryDescriptor_withPhysicalAddress",
        "kpi_IOMemoryMap_getVirtualAddress",
        "kpi_IORegistryEntry_copyProperty",
        "kpi_IORegistryEntry_setPropObj",
        "kpi_IOSetProcessorCacheMode",
        "kpi_IOSleep",
        "kpi_OSArray_setObject",
        "kpi_OSArray_withCapacity",
        "kpi_OSData_getBytesNoCopy",
        "kpi_OSData_getLength",
        "kpi_OSData_withBytes",
        "kpi_OSMetaClassBase_metaCast",
        "kpi_OSObject_release",
        "kpi_kernel_task",
        "kpi_ml_io_map",
        "kpi_ml_static_ptovirt",
    }),
    "driver-storage": frozenset({
        "kpi_IOBSDNameMatching",
        "kpi_IOBSDRegistryEntryForDeviceTree",
        "kpi_IOCreateThread",
        "kpi_IOExitThread",
        "kpi_IOFreeData",
        "kpi_IOLog",
        "kpi_IOMallocData",
        "kpi_IOMemoryDescriptor_map",
        "kpi_IOMemoryDescriptor_withPhysicalAddress",
        "kpi_IOMemoryMap_getVirtualAddress",
        "kpi_IORegistryEntry_copyParentEntry",
        "kpi_IORegistryEntry_copyProperty",
        "kpi_IORegistryEntry_getRegistryEntryID",
        "kpi_IORegistryEntry_setPropObj",
        "kpi_IORegistryEntry_setPropStr",
        "kpi_IORegistryEntry_setPropU64",
        "kpi_IOService_getMatchingServices",
        "kpi_IOService_getPlatform",
        "kpi_IOService_serviceMatching",
        "kpi_IOSleep",
        "kpi_OSCollectionIterator_getNextObject",
        "kpi_OSData_getBytesNoCopy",
        "kpi_OSData_getLength",
        "kpi_OSData_withBytes",
        "kpi_OSMetaClassBase_metaCast",
        "kpi_OSObject_release",
        "kpi_OSObject_retain",
        "kpi_OSString_getCStringNoCopy",
        "kpi_PE_parse_boot_argn",
        "kpi_gIOServicePlane",
        "kpi_uuid_parse",
    }),
    "platform-mailbox": MAILBOX_IO_IMPORTS | MAILBOX_PREPARE_IMPORTS,
    "driver-audio": frozenset({"kpi_IOLog"}),
    "driver-display": MAILBOX_IO_IMPORTS | frozenset({
        "kpi_IOLog",
        "kpi_IOMallocData",
        "kpi_IOSleep",
        "kpi_PE_parse_boot_argn",
        "kpi_absolutetime_to_nanoseconds",
        "kpi_clock_get_uptime",
        "kpi_ml_io_map",
    }),
    "kernel-keystore": MAILBOX_IO_IMPORTS | MAILBOX_PREPARE_IMPORTS | IOKIT_IMPORTS | STORAGE_IMPORTS | frozenset({
        "kpi_IOCreateThread",
        "kpi_IOFreeData",
        "kpi_IOLockAlloc",
        "kpi_IOLockFree",
        "kpi_IOLockLock",
        "kpi_IOLockSleepDeadline",
        "kpi_IOLockUnlock",
        "kpi_IOLockWakeup",
        "kpi_IOMallocData",
        "kpi_IOMemoryDescriptor_getLength",
        "kpi_IOMemoryDescriptor_readBytes",
        "kpi_IOMemoryDescriptor_writeBytes",
        "kpi_IORegistryEntry_setName",
        "kpi_IORegistryEntry_setPropStr",
        "kpi_IOService_attach",
        "kpi_IOService_ctor",
        "kpi_IOService_getResourceService",
        "kpi_IOService_init",
        "kpi_IOService_registerService",
        "kpi_IOService_start",
        "kpi_OSMetaClass_ctor",
        "kpi_OSMetaClass_instanceConstructed",
        "kpi_mach_absolute_time",
        "kpi_nanoseconds_to_absolutetime",
        "kpi_nv_gMetaClass_AppleNVMeEAN",
        "kpi_vtable_IOService",
        "kpi_vtable_OSMetaClass",
        "kpi_IOService_serviceMatching",
        "kpi_OSDictionary_setObject",
        "kpi_OSDictionary_withCapacity",
        "kpi_OSString_withCString",
        "kpi_IOBSDNameMatching",
        "kpi_IOBSDRegistryEntryForDeviceTree",
        "kpi_IORegistryEntry_getRegistryEntryID",
        "kpi_IORegistryEntry_isParent",
        "kpi_IOService_getMatchingServices",
        "kpi_IOSleep",
        "kpi_OSCollectionIterator_getNextObject",
        "kpi_OSString_getCStringNoCopy",
        "kpi_PE_parse_boot_argn",
        "kpi_absolutetime_to_nanoseconds",
        "kpi_clock_get_uptime",
        "kpi_uuid_parse",
        "pectin_storage_nvme_open", "pectin_storage_nvme_read",
        "pectin_storage_nvme_write", "pectin_storage_nvme_sync",
        "pectin_storage_sd_open", "pectin_storage_sd_read",
        "pectin_storage_sd_write", "pectin_storage_sd_sync",
    }),
    "kernel-runtime": frozenset({
        "kpi_IOFindBSDRoot",
        "kpi_IOMallocData",
        "kpi_OSKextLoadKextWithIdentifier",
        "kpi_OSKext_sKextLock",
        "kpi_PE_parse_boot_argn",
        "pectin_addon_slot",
        "pectin_ethernet_hooks",
        "pectin_kept_sites",
        *(f"pectin_startup_{name}" for name in STARTUP_TABLES),
        "kpi_PE_get_default",
        "kpi_proc_selfname",
        "kpi_sysctl_handle_int",
    }),
    "driver-bluetooth": MAILBOX_IO_IMPORTS | BLUETOOTH_IMPORTS,
    "driver-ethernet": ETHERNET_IMPORTS,
    "driver-gpio": GPIO_IMPORTS,
    "driver-serial": SERIAL_IMPORTS,
    "driver-wifi": WIFI_BOOT_IMPORTS,
    "driver-rtc": MAILBOX_IO_IMPORTS | RTC_IMPORTS,
    "driver-nvram": NVRAM_IMPORTS,
    "driver-sensors": MAILBOX_IO_IMPORTS | SENSOR_IMPORTS | SMC_IMPORTS,
    "kernel-iokit": IOKIT_IMPORTS,
    "platform-bcm2712": MAILBOX_IO_IMPORTS | frozenset({
        "kpi_IOLog",
        "kpi_IORegistryEntry_fromPath",
        "kpi_IORegistryEntry_getPlane",
        "kpi_IORegistryEntry_setPropObj",
        "kpi_OSData_withBytes",
        "kpi_OSObject_release",
        "kpi_PE_parse_boot_argn",
        "kpi_ml_get_cpu_count",
        "kpi_ml_io_map",
    }),
    "platform-rp1": RP1_IMPORTS,
    "driver-gpu": GPU_IMPORTS,
    "driver-power": MAILBOX_IO_IMPORTS | MAILBOX_PREPARE_IMPORTS | MAILBOX_IRQ_IMPORTS
                    | POWER_IMPORTS | BUTTON_IMPORTS,
}


# These Rust libraries share a single kernel-runtime archive. Startup calls
# their Rust APIs, while native callers can still select their other methods.
STARTUP_OWNERS = (
    "driver-bluetooth", "driver-ethernet", "driver-gpio", "driver-nvram", "driver-power",
    "driver-rtc", "driver-sensors", "driver-serial", "driver-storage", "driver-usb", "driver-wifi", "kernel-keystore",
    "platform-bcm2712", "platform-mailbox", "platform-rp1",
)


def check_startup_owners(
    archive: Path, exports: list[str], build: Path, callers: list[Path], *, synthetic: bool, native_wifi: bool
) -> frozenset[str]:
    """Check each owner in isolation using the actual startup and native references."""
    symbols = subprocess.check_output(["llvm-nm", "-g", "--format=posix", archive], text=True)
    definitions = {name: set() for name in STARTUP_OWNERS}
    startup = set()
    provided = set()
    owner = None
    for line in symbols.splitlines():
        if line.endswith(":"):
            # Archive members begin with crate_name[-metadata]. No Rust
            # mangling or codegen unit number is part of this interface.
            owner = line.partition(".")[0].partition("-")[0].removeprefix("pectin_").replace("_", "-")
        elif line:
            symbol, kind, *_ = line.split()
            if kind == "U" and owner == "kernel-runtime":
                startup.add(symbol)
            elif kind != "U":
                provided.add(symbol)
                if owner in definitions:
                    definitions[owner].add(symbol)

    # Only genuine Pectin C++ services provided by these translation units
    # may satisfy the startup bindings. Keep all KPI imports explicit.
    native = subprocess.check_output(["llvm-nm", "-jg", "--defined-only", *callers], text=True)
    services = {name for name in native.splitlines() if name.startswith("_ZN6pectin")}
    expected = KERNEL_IMPORTS["kernel-runtime"] | (startup & services)
    direct = startup - provided
    if direct != expected:
        raise ValueError(f"Unexpected direct startup imports in {archive}: {sorted(direct ^ expected)}")
    for name, defined in definitions.items():
        if name == "driver-usb":
            if missing := USB_ENTRIES - defined:
                raise ValueError(f"Missing Apple USB entries: {sorted(missing)}")
            roots = USB_ENTRIES
        else:
            roots = startup & defined
        if not roots:
            raise ValueError(f"No direct Rust startup caller for {name}")
        inspection = build / f"{name.replace('-', '_')}_startup.o"
        link_rust_object(archive, sorted(roots | defined.intersection(exports)), inspection)
        owner_imports = KERNEL_IMPORTS[name]
        if name == "driver-wifi":
            if native_wifi:
                owner_imports |= SKYWALK_TX_IMPORTS | SKYWALK_RX_IMPORTS | WCL_IMPORTS | {
                    "kpi_mach_absolute_time", "pectin_wifi_start_station",
                }
            else:
                owner_imports |= WIFI_DEBUG_IMPORTS
            if synthetic:
                # Synthetic KPIs omit native Wi-Fi callers. Verify all of this
                # owner's exports without adding unused symbols to the driver.
                wifi_exports = {symbol for symbol in defined if re.fullmatch(r"pectin_[A-Za-z0-9_]+", symbol)}
                all_wifi = build / "driver_wifi_abi.o"
                link_rust_object(archive, sorted(roots | wifi_exports), all_wifi)
                check_rust_object(all_wifi, owner_imports | SKYWALK_TX_IMPORTS | WCL_IMPORTS)
        check_rust_object(inspection, owner_imports)
        expected |= owner_imports
    return expected


def build_rust_objects(
    root: Path, build: Path, callers: list[Path], *, synthetic: bool, native_wifi: bool
) -> list[Path]:
    """Link and inspect the Rust entry points used by this driver configuration."""
    crates = (
        "driver-audio", "driver-camera", "driver-display", "driver-gpu",
        "driver-nvme", "driver-sdhci",
        "kernel-iokit", "kernel-runtime",
    )
    # The native Wi-Fi and diagnostic builds use different subsets of the ABI.
    # Keep host-only exports out of both. Never select a compiler helper as a root.
    undefined = subprocess.check_output(["llvm-nm", "-ju", *callers], text=True)
    imports = {
        name for name in undefined.splitlines()
        if name.startswith("pectin_") or name in REGISTRATION_WRAPPERS
    }
    # The root, process and EAN entries are reached directly from XNU.
    imports.update(USB_ENTRIES)
    imports.update(target for _, target in NVSTORE_REDIRECTS)
    imports.update({"pectin_find_bsd_root", "pectin_hv_vmm_present_hook"})
    subprocess.run([
        "bazelisk", "--ignore_all_rc_files", "build", "--lockfile_mode=error", "-c", "opt",
        "--repo_env=ASPECT_TOOLS_TELEMETRY=-all", "--symlink_prefix=build/kernel/bazel-",
        "--platforms=@rules_rs//rs/platforms:aarch64-unknown-none-softfloat",
        "--@rules_rust//rust/settings:extra_rustc_flag=-Ctarget-feature=+reserve-x18",
        "--@rules_rust//rust/settings:extra_rustc_flag=-Copt-level=s",
        "--@rules_rust//rust/settings:extra_rustc_flag=-Cpanic=abort",
        f"--define=pectin_wifi_debug_station={int(not native_wifi)}",
        *(f"//crates/{crate}" for crate in crates),
    ], cwd=root, check=True)
    objects = []
    for crate in crates:
        name = crate.replace("-", "_")
        archive = root / "build/kernel/bazel-bin/crates" / crate / f"libpectin_{name}.a"
        defined = subprocess.check_output(["llvm-nm", "-jg", "--defined-only", archive], text=True).splitlines()
        exports = sorted(imports.intersection(defined))
        if not exports:
            raise ValueError(f"No native caller for Rust driver {crate}")
        obj = build / f"{name}.o"
        link_rust_object(archive, exports, obj)
        # Separate staticlibs can pull in the same strong definition from core
        # (e.g. CStr::from_bytes_until_nul). Only the native ABI is shared.
        subprocess.run([
            "llvm-objcopy", *(f"--keep-global-symbol={symbol}" for symbol in exports), obj,
        ], check=True)
        expected = KERNEL_IMPORTS.get(crate, frozenset())
        if crate == "kernel-runtime":
            expected = check_startup_owners(archive, exports, build, callers, synthetic=synthetic, native_wifi=native_wifi)
        check_rust_object(obj, expected)
        objects.append(obj)
    return objects


def check_rust_object(obj: Path, expected_imports: frozenset[str] = frozenset()) -> None:
    # XNU reserves x18 and exceptions do not save FP/SIMD state. Check the
    # reachable code, including anything pulled in from the Rust toolchain.
    symbols = subprocess.check_output(["llvm-nm", obj], text=True)
    undefined = subprocess.check_output(["llvm-nm", "-ju", obj], text=True)
    imports = set(undefined.splitlines())
    if imports != expected_imports:
        raise ValueError(f"Unexpected kernel imports in {obj}: {sorted(imports ^ expected_imports)}")
    if re.search(r"rust_begin_unwind|rust_eh_personality", symbols):
        raise ValueError(f"Unexpected kernel runtime dependency in {obj}")
    disassembly = subprocess.check_output(["llvm-objdump", "-d", "--no-show-raw-insn", obj], text=True)
    for line in disassembly.splitlines():
        instruction = re.match(r"\s*[0-9a-f]+:\s+(.*)", line)
        if instruction and re.search(r"\b(?:[wx]18|[bhsdqvz][0-9]+)\b|<unknown>", instruction[1]):
            raise ValueError(f"Unsupported kernel instruction in {obj}: {line}")


def main() -> None:
    here = Path(__file__).resolve().parent
    ap = argparse.ArgumentParser()
    ap.add_argument("--kc-ref", type=Path,
                    default=Path(os.environ.get("PECTIN_KC_REF", "build/work/vma2_arm64.img")))
    ap.add_argument("--kc-in", type=Path,
                    default=Path(os.environ.get("PECTIN_KC_IN", "build/work/vma2_arm64_e.img")))
    ap.add_argument("--kc-out", type=Path,
                    default=Path(os.environ.get("PECTIN_KC_IN", "build/work/vma2_arm64_e.img")))
    ap.add_argument("--build-dir", type=Path,
                    default=Path(os.environ.get("PECTIN_BUILD_DIR", "build/pectin-kext")))
    ap.add_argument("--compile-only", action="store_true",
                    help="Compile and link ELF without modifying kernelcache")
    ap.add_argument("--synthetic-kpi", action="store_true",
                    help="Use synthetic KPI stubs for CI/host -Werror compile checks without Apple kernelcache")
    args = ap.parse_args()
    native_wifi = os.environ.get("PECTIN_WIFI_NATIVE_RUNTIME") == "1"
    if native_wifi and args.synthetic_kpi:
        raise SystemExit("ERROR: native Wi-Fi requires the verified 26B131 kernelcache")

    if args.synthetic_kpi and not args.compile_only:
        raise SystemExit(
            'ERROR: --synthetic-kpi is restricted to --compile-only verification '
            'and cannot patch or emit deployable hardware images.'
        )

    tools = ('clang++', 'ld.lld', 'llvm-objcopy', 'llvm-nm', 'llvm-objdump', 'bazelisk')
    missing_tools = [t for t in tools if shutil.which(t) is None]
    if missing_tools:
        raise SystemExit(
            f'ERROR: missing required toolchain binaries in PATH: {", ".join(missing_tools)}'
        )

    build = args.build_dir
    build.mkdir(parents=True, exist_ok=True)

    # 1. Auto-generate KPI linker script and vtable slot header
    kpi_cmd = ["python3", str(here / "bindings.py"), "--out-dir", str(build)]
    kpi_cmd += ["--synthetic"] if args.synthetic_kpi else ["--kc", str(args.kc_ref)]
    subprocess.run(kpi_cmd, check=True)
    nv_syms = resolve_nvstore_symbols(args.kc_ref, args.synthetic_kpi)
    (build / "nvstore_kpi_addrs.ld").write_text(
        "".join(f"{kpi} = {nv_syms[kc]:#x};\n" for kpi, kc in NVSTORE_DATA)
        # Only reached from the kernelcache redirects: keep them alive under --gc-sections.
        + "".join(f"EXTERN({fn})\n" for _, fn in NVSTORE_REDIRECTS)
    )

    gen_aes_kpi(build, args.kc_ref, args.synthetic_kpi)
    hid_slots = gen_pwrbtn_kpi(build, args.kc_ref, args.synthetic_kpi)
    if native_wifi:
        subprocess.run(["python3", str(here / "gen_wifi_native_boot.py"),
                        "--kc", str(args.kc_ref), "--out-dir", str(build),
                        "--wcl-verifier", str(here.parents[1] / "tests/wifi/verify_wifi_native_wcl.py")], check=True)

    # 2. Compile the freestanding Rust and C++20 driver objects.
    root = here.parents[1]
    callers = []
    source_dirs = [here.parent / "runtime", root / "platform/bcm2712",
                   *sorted(d for d in (root / "drivers").rglob("*") if d.is_dir())]
    units = {}
    for directory in source_dirs:
        for unit in directory.iterdir():
            if unit.suffix == ".cpp":
                if unit.name in units:
                    raise ValueError(f"Duplicate compilation unit {unit.name}")
                units[unit.name] = unit
    diagnostics = os.environ.get("PECTIN_EL2_DIAGNOSTICS", "0")
    if diagnostics not in ("0", "1"):
        raise ValueError("PECTIN_EL2_DIAGNOSTICS must be 0 or 1")
    cflags = [
        "clang++",
        f"-DPECTIN_EL2_DIAGNOSTICS={diagnostics}",
        "--target=aarch64-none-elf",
        "-std=c++20",
        "-ffreestanding", "-nostdinc++",
        "-nostdlib",
        "-O2", "-fno-unroll-loops",
        "-ffunction-sections", "-fdata-sections",
        "-mcpu=cortex-a76",
        "-mgeneral-regs-only",
        f"-I{root}/crates/driver-wifi/native",
        # XNU reserves x18 and does not preserve it across exceptions.
        "-ffixed-x18",
        "-fno-pic",
        "-fno-pie",
        "-fno-exceptions",
        "-fno-rtti",
        "-fno-stack-protector",
        "-fno-threadsafe-statics",
        "-fno-use-cxa-atexit",
        "-fno-builtin",
        "-Wall",
        "-Wextra",
        "-Werror",
        f"-I{here}", *[f"-I{d}" for d in source_dirs],
        f"-I{build}",
    ]
    # Fit the drivers in the fixed image budget. Header and discovery code
    # use -Oz, the V3D queue and service use -Os, and block I/O keeps -O2.
    compact = {
        "cam_rp1_csi.cpp", "cam_uvc_bridge.cpp",
        "hdmi_audio_bcm2712.cpp", "hdmi_audio_iokit.cpp",
    }
    size_opt_sources = {
        "v3d_service.cpp", "v3d71_hw.cpp",
        "wifi_native_registry.cpp",
        "hevc_engine.cpp", "hevc_service.cpp",
    }
    active_sources = list(SOURCES)
    for src_name in (*active_sources, *(NATIVE_WIFI_SOURCES if native_wifi else ())):
        obj = build / (Path(src_name).stem + ".o")
        opt = ["-Oz"] if src_name in compact else ["-Os"] if src_name in size_opt_sources else []
        subprocess.run([*cflags, *opt, "-c", str(units[src_name]), "-o", str(obj)], check=True)
        callers.append(obj)
    objs = build_rust_objects(root, build, callers, synthetic=args.synthetic_kpi, native_wifi=native_wifi) + callers

    # 3. Link at the exact addresses inside acfs, in ascending order
    ld_path = build / "pi5_kext.ld"
    native_link = "".join(
        f'INCLUDE "{build / f"wifi_native_{name}_addrs.ld"}"\n' for name in ("boot", "wcl")
    ) if native_wifi else ""
    ld_path.write_text(f"""
INCLUDE "{build / 'vma2_kpi_addrs.ld'}"
INCLUDE "{build / 'nvstore_kpi_addrs.ld'}"
INCLUDE "{build / 'aes_kpi_addrs.ld'}"
INCLUDE "{build / 'pwrbtn_kpi_addrs.ld'}"
{native_link}
EXTERN({" ".join(sorted(USB_ENTRIES))})
ENTRY(pectin_find_bsd_root)
pectin_addon_slot = {ADDON_SLOT_VA:#x};
SECTIONS {{
  . = {KEXT_RX_VA:#x};
  .text : ALIGN(16) {{
    *(.text.startup*)
    *(.text*)
  }}
  _rx_end = .;

  . = {KEXT_RO_VA:#x};
  .rodata : ALIGN(16) {{
    KEEP(*(.rodata.apple_usb_msi_frame))
    *(.rodata*)
    {startup_tables(hid_slots)}
  }}
  _ro_end = .;

  . = {KEXT_RW_VA:#x};
  .data : ALIGN(16) {{
    pectin_kept_sites = .;
    QUAD(0)
    *(.data*)
  }}
  .bss : ALIGN(16) {{
    *(.bss*)
    *(COMMON)
  }}
  _rw_end = .;

  /DISCARD/ : {{ *(.comment) *(.note*) *(.eh_frame*) *(.ARM*) }}
}}
""")

    elf_name = "pi5_kext_SYNTHETIC_DO_NOT_DEPLOY.elf" if args.synthetic_kpi else "pi5_kext.elf"
    elf_path = build / elf_name
    subprocess.run(
        ["ld.lld", "-T", str(ld_path), "--gc-sections", "-z", "max-page-size=16384",
         "-u", "pectin_hv_vmm_present_hook",
         *[str(o) for o in objs], "-o", str(elf_path)],
        check=True,
    )

    # 4. Extract RO, RX and RW payloads and verify symbol & size invariants
    ro_bin = build / ("pi5_kext_ro.synthetic.tmp" if args.synthetic_kpi else "pi5_kext_ro.bin")
    rx_bin = build / ("pi5_kext_rx.synthetic.tmp" if args.synthetic_kpi else "pi5_kext_rx.bin")
    rw_bin = build / ("pi5_kext_rw.synthetic.tmp" if args.synthetic_kpi else "pi5_kext_rw.bin")
    subprocess.run(
        ["llvm-objcopy", "-O", "binary", "-j", ".rodata", str(elf_path), str(ro_bin)],
        check=True,
    )
    subprocess.run(
        ["llvm-objcopy", "-O", "binary", "-j", ".text", str(elf_path), str(rx_bin)],
        check=True,
    )
    subprocess.run(
        ["llvm-objcopy", "-O", "binary", "-j", ".data", str(elf_path), str(rw_bin)],
        check=True,
    )

    nm_out = subprocess.check_output(["llvm-nm", str(elf_path)], text=True)
    syms: dict[str, int] = {}
    for line in nm_out.splitlines():
        parts = line.split()
        if len(parts) >= 3:
            try:
                syms[parts[2]] = int(parts[0], 16)
            except ValueError:
                pass

    ro_bytes = ro_bin.read_bytes()
    rx_bytes = rx_bin.read_bytes()
    rw_bytes = rw_bin.read_bytes()
    if args.synthetic_kpi:
        ro_bin.unlink(missing_ok=True)
        rx_bin.unlink(missing_ok=True)
        rw_bin.unlink(missing_ok=True)
    ro_span = syms["_ro_end"] - KEXT_RO_VA
    rx_span = syms["_rx_end"] - KEXT_RX_VA
    rw_span = syms["_rw_end"] - KEXT_RW_VA
    entry_va = syms["pectin_find_bsd_root"]
    vmm_hook_va = syms["pectin_hv_vmm_present_hook"]

    assert len(ro_bytes) <= KEXT_RO_MAX and ro_span <= KEXT_RO_MAX, (
        f"RO overflow: {ro_span:#x} > {KEXT_RO_MAX:#x}"
    )
    assert 0 < len(rx_bytes) <= KEXT_RX_MAX and rx_span <= KEXT_RX_MAX, (
        f"RX overflow: {rx_span:#x} > {KEXT_RX_MAX:#x}"
    )
    assert rw_span <= KEXT_RW_MAX, f"RW overflow: {rw_span:#x} > {KEXT_RW_MAX:#x}"

    print(
        f"[pectin:kext] Built driver suite: RX={len(rx_bytes)}B @ {KEXT_RX_VA:#x} | "
        f"RO={len(ro_bytes)}B @ {KEXT_RO_VA:#x} | "
        f"RW(data+bss)={rw_span}B ({len(rw_bytes)}B init) @ {KEXT_RW_VA:#x} | "
        f"entry={entry_va:#x}"
    )
    if args.compile_only:
        return

    # 5. Inject RO+RX payloads, zero+write RW payload, and patch bsd_init BL -> entry
    kc = bytearray(args.kc_in.read_bytes())
    host_kext.retire(kc)

    ro_off = KEXT_RO_VA - VIRT_BASE
    if ro_bytes:
        kc[ro_off : ro_off + len(ro_bytes)] = ro_bytes
    slot_off = ADDON_SLOT_VA - VIRT_BASE
    kc[slot_off : slot_off + ADDON_SLOT_BYTES] = empty_addon_slot()

    rx_off = KEXT_RX_VA - VIRT_BASE
    kc[rx_off : rx_off + len(rx_bytes)] = rx_bytes

    rw_off = KEXT_RW_VA - VIRT_BASE
    kc[rw_off : rw_off + rw_span] = b"\x00" * rw_span
    if rw_bytes:
        kc[rw_off : rw_off + len(rw_bytes)] = rw_bytes

    # Persistent xART/EAN store: AppleNVMeEAN::ean* -> kernel-keystore.
    # Stock AppleVirtualPlatformXART::initialize_key/load/save stay intact.
    for kc_name, kext_fn in NVSTORE_REDIRECTS:
        fn_va = nv_syms[kc_name]
        target = syms[kext_fn]
        off = fn_va - VIRT_BASE
        insn0, insn1 = struct.unpack_from("<II", kc, off)
        new_b = branch(fn_va + 4, target)
        already = False  # a `b` into the kext region from an earlier injection is fine to replace
        if (insn1 & 0xfc000000) == 0x14000000:
            imm26 = insn1 & 0x3ffffff
            if imm26 & (1 << 25):
                imm26 -= (1 << 26)
            already = KEXT_RX_VA <= fn_va + 4 + (imm26 << 2) < KEXT_RX_VA + KEXT_RX_MAX
        if insn0 != BTI_C or (insn1 != PACIBSP and not already):
            raise RuntimeError(f"Unexpected prologue at {kc_name} {fn_va:#x}: {insn0:#010x} {insn1:#010x}")
        struct.pack_into("<I", kc, off + 4, new_b)
        print(f"[pectin:kext] nvstore redirect {kc_name} @ {fn_va + 4:#x} -> {kext_fn} {target:#x}")

    hook_off = HOOK_BL_VA - VIRT_BASE
    cur_insn = struct.unpack_from("<I", kc, hook_off)[0]
    new_insn = branch(HOOK_BL_VA, entry_va, link=True)
    cur_is_kext_bl = False
    if (cur_insn & 0xfc000000) == 0x94000000:
        imm26 = cur_insn & 0x3ffffff
        if imm26 & (1 << 25):
            imm26 -= (1 << 26)
        cur_target = HOOK_BL_VA + (imm26 << 2)
        cur_is_kext_bl = (KEXT_RX_VA <= cur_target < KEXT_RX_VA + KEXT_RX_MAX)
    if cur_insn not in (HOOK_EXPECTED_INSN, new_insn) and not cur_is_kext_bl:
        raise RuntimeError(f"Unexpected instruction at {HOOK_BL_VA:#x}: {cur_insn:#010x}")
    struct.pack_into("<I", kc, hook_off, new_insn)

    vmm_off = VMM_HOOK_VA - VIRT_BASE
    cur_vmm = struct.unpack_from("<I", kc, vmm_off)[0]
    new_vmm = branch(VMM_HOOK_VA, vmm_hook_va)
    cur_is_kext_b = False
    if (cur_vmm & 0xfc000000) == 0x14000000:
        imm26 = cur_vmm & 0x3ffffff
        if imm26 & (1 << 25):
            imm26 -= (1 << 26)
        cur_target = VMM_HOOK_VA + (imm26 << 2)
        cur_is_kext_b = (KEXT_RX_VA <= cur_target < KEXT_RX_VA + KEXT_RX_MAX)
    if cur_vmm not in (VMM_HOOK_EXPECTED_INSN, new_vmm) and not cur_is_kext_b:
        raise RuntimeError(f"Unexpected instruction at {VMM_HOOK_VA:#x}: {cur_vmm:#010x}")
    struct.pack_into("<I", kc, vmm_off, new_vmm)

    usb_symbols, _ = bindings.load_symbols(args.kc_ref)
    apple_usb.apply(kc, usb_symbols, syms)
    frame = syms["pectin_apple_usb_msi_frame"]
    if frame != KEXT_RO_VA:
        raise ValueError("Apple USB MSI frame is not at the start of driver data")
    (build / "apple_usb_frame").write_text(f"{frame:#x}\n")
    args.kc_out.write_bytes(kc)
    print(
        f"[pectin:kext] Injected into {args.kc_out} | hook {HOOK_BL_VA:#x} -> {entry_va:#x} | "
        f"vmm_hook {VMM_HOOK_VA:#x} -> {vmm_hook_va:#x}"
    )


if __name__ == "__main__":
    main()
