"""26B131 device tree comparison from kernel/pack.py at da19de3. Host use only."""
import re
import struct

from appledt import DeviceTree, Property
from kernel.pack import BCM_UART10_PA, PANIC_SIZE, PHYS_BASE, RD_PA, TC_PA, serial_device_offset
from nvram import NVRAMBootSpec, empty_bank
from usb_bridge import add_usb_bridge


def build_tree(template, args, seed, dram_size, managed_mem, panic_pa, trust_size, fb_fallback_pa,
               fb_reserve, rd_sz, frame_pa, radio_args, wifi_irq, wifi_radio, hcd_descriptor, wifi_descriptor):
    dt = DeviceTree(template)
    dt.resolve_placeholders()
    PI5_FREQ = 54000000  # BCM2712 54 MHz ARM Generic Timer crystal!
    dt.set_u32("/device-tree", "clock-frequency", PI5_FREQ)
    dt.set("/device-tree", "platform-name", b"vma2macos\x00")
    dt.put_u64("/device-tree/chosen", "dram-base", PHYS_BASE)
    dt.put_u64("/device-tree/chosen", "dram-size", dram_size)
    # System Information > Memory reads /chosen "dram-type". Every BCM2712 Pi 5 ships LPDDR4X.
    dt.put("/device-tree/chosen", "dram-type", b"LPDDR4X\x00")
    dt.put("/device-tree/chosen", "random-seed", seed)
    dt.put("/device-tree/chosen", "protected-data-access", bytes(4))
    dt.put("/device-tree/chosen", "sepfw-load-at-boot", bytes(4))
    # Machine timeouts: values are u64 picoseconds for MACHINE_TIMEOUT_UNIT_TIMEBASE timeouts like
    # debug-ack (converted with nanoseconds_to_absolutetime), -scale factors are u32. Apple's vma2
    # DT has /machine-timeouts/debug-ack-scale = 0, so debug_ack_timeout resolves to 0 and
    # DebuggerXCallEnter() falls back to 24,000,000 timebase ticks: 1 s on Apple's 24 MHz VM timer
    # but 0.44 s at the Pi's 54 MHz. Restore Apple's 1 s. The /chosen scale replaces the base 0
    # (it is not multiplied with it), so both properties are needed.
    dt.put("/device-tree/chosen/machine-timeouts", "debug-ack", struct.pack("<Q", 1_000_000_000_000))
    dt.put("/device-tree/chosen/machine-timeouts", "debug-ack-scale", struct.pack("<I", 1))
    print("[pectin:pack] DT: /chosen/machine-timeouts debug-ack=1 s (scale 1)")
    if args.sip_config:
        # XNU csr_bootstrap(): csr_config = /chosen/asmb "lp-sip0" (8-byte), like iBoot's LocalPolicy.
        # 0x6f = CSR_DISABLE_FLAGS (what `csrutil disable` sets). lp-sip1 (unauthenticated root) left off.
        sip = int(args.sip_config, 0)
        dt.put_u64("/device-tree/chosen/asmb", "lp-sip0", sip)
        print(f"[pectin:pack] SIP: lp-sip0=0x{sip:x}")
    # Keep the model and platform matching list from Apple's tree. Board
    # discovery refines the product name and description from the revision.
    if args.product_name:
        name = args.product_name.encode() + b"\x00"
        dt.put("/device-tree/product", "product-name", name)
        dt.put("/device-tree/product", "product-description", name)
        print(f"[pectin:pack] product-name={args.product_name!r}")
    if args.soc_name:
        dt.put("/device-tree/product", "product-soc-name", args.soc_name.encode() + b"\x00")
        print(f"[pectin:pack] product-soc-name={args.soc_name!r}")
    # The Pi has no Apple SEP. The normal OS still requires an iBoot container.
    dt.nodes.get("/device-tree/defaults", {}).pop("has-xart", None)
    dt.nodes.get("/device-tree/defaults", {}).pop("force-sep-nonce", None)
    dt.nodes.get("/device-tree/filesystems-props", {}).pop("isc_size", None)
    nv_spec = NVRAMBootSpec(format="chrp-v2", bank_size=0x4000, bank_count=1, common_end=0x2000)
    bank = empty_bank(nv_spec)
    dt.put("/device-tree/chosen", "nvram-proxy-data", bank)
    # macOS removes nvram-proxy-data once read; pectin's NVRAM controller starts from this copy.
    dt.put("/device-tree/chosen", "pectin-nvram-bank", bank)
    dt.put("/device-tree/chosen", "nvram-bank-size", struct.pack("<I", 0x4000))
    dt.put("/device-tree/chosen", "nvram-bank-count", struct.pack("<I", 1))
    dt.put("/device-tree/chosen", "nvram-current-bank", struct.pack("<I", 0))
    dt.put("/device-tree/chosen", "nvram-total-size", struct.pack("<I", 0x4000))
    dt.set("/device-tree/memory", "reg", struct.pack("<QQ", PHYS_BASE, managed_mem))
    # XNU check_for_panic_log() maps /pram reg[0] (u64 PA) for /chosen embedded-panic-log-size
    # (u32) bytes and points gPanicBase/panic_info at it. Apple's vma2 template has /pram reg = 0
    # and no size, so both stay NULL, debug_buf_size is 0 and SavePanicInfo() faults writing the
    # header through panic_info (nested abort, no panic log).
    dt.set("/device-tree/pram", "reg", struct.pack("<QQ", panic_pa, PANIC_SIZE))
    dt.put("/device-tree/chosen", "embedded-panic-log-size", struct.pack("<I", PANIC_SIZE))
    print(f"[pectin:pack] DT: /pram reg={panic_pa:#x}+{PANIC_SIZE:#x} (top of DRAM, unmanaged), "
          f"/chosen embedded-panic-log-size={PANIC_SIZE:#x}, dram-size=memSizeActual={dram_size:#x}, memSize={managed_mem:#x}")
    dt.put("/device-tree/chosen/memory-map", "TrustCache", struct.pack("<QQ", TC_PA, trust_size))
    dt.put("/device-tree/chosen/memory-map", "Framebuffer", struct.pack("<QQ", fb_fallback_pa, fb_reserve))

    if rd_sz:
        dt.put("/device-tree/chosen", "boot-ramdmg-size", struct.pack("<Q", rd_sz))
        dt.put("/device-tree/chosen", "boot-ramdmg-extents", struct.pack("<QQ", RD_PA, rd_sz))
        dt.put("/device-tree/chosen", "apfs-preboot-uuid", b"D10C5F4D-49C2-499F-96A2-16C7463AC473\x00")

        # APFS and USB/NVMe may register in either order. Match Apple's
        # restore volume directly, before any installation disk is opened.
        dt.put("/device-tree/chosen", "root-matching",
               b"<dict><key>IOProviderClass</key><string>AppleAPFSVolume</string>"
               b"<key>IOPropertyMatch</key><dict><key>UUID</key>"
               b"<string>D10C5F4D-49C2-499F-96A2-16C7463AC473</string></dict></dict>\x00")

    # Four logical CPU IDs are exposed by the monitor, including any parked cores.
    for cpu in tuple(dt.children["/device-tree/cpus"]):
        name = cpu.rsplit("/", 1)[-1]
        if re.fullmatch(r"cpu[0-9]+", name) and int(name[3:]) >= 4:
            dt.detach(cpu)
    for index in range(4):
        cpu = f"/device-tree/cpus/cpu{index}"
        for prop, hz in (("timebase-frequency", PI5_FREQ), ("clock-frequency", 2400000000),
                         ("fixed-frequency", PI5_FREQ)):
            dt.set_u64(cpu, prop, hz)
        dt.set(cpu, "state", (b"waiting" if index else b"running") + bytes(1))

    bus = "/device-tree/arm-io"
    base = 1 << 36
    dt.set(bus, "ranges", struct.pack("<3Q", 0, base, base))
    devices = {
        "uart0": ((BCM_UART10_PA, 4096),),
        "gic": ((0x107fff9000, 4096), (0x107fffa000, 8192)),
    }
    dt.set(bus + "/gic", "compatible", b"ARM,gicv2" + bytes(1))
    if args.keep_rtc:
        devices["pl031-rtc"] = ((0x107c003000, 4096),)
    else:
        dt.detach(bus + "/pl031-rtc")
    for device, regions in devices.items():
        registers = b"".join(struct.pack("<QQ", pa - base, size) for pa, size in regions)
        dt.set(f"{bus}/{device}", "reg", registers)
    # Detach Apple Virtualization devices absent on Pi 5. In particular,
    # iosurface-mapper (reg 0x20210000 -> PA 0x10_2021_0000) writes into
    # unowned BCM2712 SoC address space during boot and silences GIC-400 nIRQ
    # across all four cores.
    for device in ("pcie", "aes", "avp-ctrr", "avp-rtc", "avp-sealed-registers",
                   "gfx", "iosurface-mapper", "pl061-buttons", "pvpanic"):
        dt.detach(f"{bus}/{device}")
    add_usb_bridge(dt, frame_pa)
    # /product/util is the Apple Virtual Platform util-storage region map. Only
    # AppleVirtIOUtilStorageDevice consumes it (it matches a VirtIO device the Pi does not have:
    # 0 instances), but AppleNVMe.framework's AppleNVMeDeviceSupportsPanicLogAccess() returns 1
    # as soon as IODeviceTree:/product/util exists. DumpPanic then asks for the NVMe panic-log
    # namespace service, which no driver publishes, and _os_crash()es every launch (KeepAlive
    # Crashed=true -> every 2 min). Without the node it searches IOMedia for a panic-log
    # partition, finds none and carries on, as on hardware without that storage.
    removed_util = dt.detach("/device-tree/product/util")
    if removed_util:
        print("[pectin:pack] DT: dropped /product/util (no AVP util storage on Pi 5)")
    if args.boot_uuid:
        # iBoot sets /chosen boot-uuid to the boot volume group's UUID (string + NUL); XNU's
        # kern.bootuuid sysctl and APFS's boot-volume predicate read it.
        dt.put("/device-tree/chosen", "boot-uuid", args.boot_uuid.encode() + b"\x00")
        print(f"[pectin:pack] DT: /chosen boot-uuid={args.boot_uuid}")
    if "/device-tree/port-virtual-1" in dt.children.get("/device-tree", []):
        dt.children["/device-tree"].remove("/device-tree/port-virtual-1")
        del dt.nodes["/device-tree/port-virtual-1"]

    # Register display-subsystem node under /arm-io so IOMobileFramebuffer.framework's
    # getDisplayListNumber() counts the reference framebuffer.
    disp_path = "/device-tree/arm-io/disp0"
    dt.nodes[disp_path] = {
        "name": Property("name", b"disp0\x00"),
        "device_type": Property("device_type", b"display-subsystem\x00"),
        "compatible": Property("compatible", b"pectin,pi5-display\x00"),
    }
    dt.children.setdefault("/device-tree/arm-io", []).append(disp_path)
    dt.children[disp_path] = []

    # Register BCM2712 V3D 7.1 GPU node under /arm-io with its hardware GIC-400 SPIs
    # (verified from bcm2712-rpi-5-b.dtb & Linux drivers/gpu/drm/v3d/v3d_irq.c):
    #   source 0: HUB   (TFU + MMU) = GIC_SPI 250 -> INTID 282, level-high (kIOInterruptTypeLevel=1)
    #   source 1: CORE0 (CL + CSD)  = GIC_SPI 249 -> INTID 281, level-high (kIOInterruptTypeLevel=1)
    v3d_path = "/device-tree/arm-io/v3d"
    gic_phandle = dt.get("/device-tree/arm-io/gic", "AAPL,phandle")
    dt.nodes[v3d_path] = {
        "name": Property("name", b"v3d\x00"),
        "compatible": Property("compatible", b"pectin,pi5-v3d\x00"),
        "reg": Property("reg", struct.pack("<QQQQ", 0x02000000, 0x4000, 0x02008000, 0x6000)),
        "interrupt-parent": Property("interrupt-parent", gic_phandle),
        "interrupts": Property("interrupts", struct.pack("<IIII", 282, 1, 281, 1)),
    }
    dt.children.setdefault("/device-tree/arm-io", []).append(v3d_path)
    dt.children[v3d_path] = []

    # BCM2712 MIP0 translates MSI-X writes to edge-triggered GIC SPIs.
    # Reserve vectors 0..5 for bank 0 and the five header UARTs, 6 for Ethernet,
    # 7..8 for RP1 CSI0/CSI1, and 9..10 for header I2C1/SPI0.
    mip_path = "/device-tree/arm-io/rp1-msi"
    dt.nodes[mip_path] = {
        "name": Property("name", b"rp1-msi\x00"),
        "compatible": Property("compatible", b"brcm,bcm2712-mip\x00"),
        "reg": Property("reg", struct.pack("<QQ", 0x130000, 0xc0)),
        "interrupt-parent": Property("interrupt-parent", gic_phandle),
        "interrupts": Property("interrupts", b"".join(struct.pack("<II", 160+i, 0) for i in range(11))),
    }
    dt.children["/device-tree/arm-io"].append(mip_path)
    dt.children[mip_path] = []

    # MIP1 turns PCIe1's first MSI vector into GIC SPI 255 for the NVMe driver.
    nvme_msi_path = "/device-tree/arm-io/nvme-msi"
    dt.nodes[nvme_msi_path] = {
        "name": Property("name", b"nvme-msi\x00"),
        "compatible": Property("compatible", b"brcm,bcm2712-mip\x00"),
        "reg": Property("reg", struct.pack("<QQ", 0x131000, 0xc0)),
        "interrupt-parent": Property("interrupt-parent", gic_phandle),
        "interrupts": Property("interrupts", struct.pack("<II", 287, 0)),
    }
    dt.children["/device-tree/arm-io"].append(nvme_msi_path)
    dt.children[nvme_msi_path] = []

    # BCM2712 HEVC decoder interrupt provider (GIC SPI 98 = INTID 130). Default-on unless pi5_hevc_irq=0.
    if "pi5_hevc_irq=0" not in radio_args:
        hevc_path = "/device-tree/arm-io/hevc"
        if hevc_path in dt.nodes:
            raise SystemExit("duplicate HEVC interrupt provider")
        dt.nodes[hevc_path] = {
            "name": Property("name", b"hevc\x00"),
            "compatible": Property("compatible", b"pectin,pi5-hevc\x00"),
            "reg": Property("reg", struct.pack("<QQQQ", 0x800000, 0x10000, 0x840000, 0x1000)),
            "interrupt-parent": Property("interrupt-parent", gic_phandle),
            "interrupts": Property("interrupts", struct.pack("<II", 130, 1)),
        }
        dt.children["/device-tree/arm-io"].append(hevc_path)
        dt.children[hevc_path] = []

    if wifi_irq or wifi_radio:
        # Dedicated BCM2712 WLAN SDHCI. Both Pi 5 DTBs specify SPI 274, level high.
        wifi_path = "/device-tree/arm-io/sdio2"
        dt.nodes[wifi_path] = {
            "name": Property("name", b"sdio2\x00"),
            "compatible": Property("compatible", b"brcm,bcm2712-sdhci\x00"),
            "reg": Property("reg", struct.pack("<QQ", 0x01100000, 0x600)),
            "interrupt-parent": Property("interrupt-parent", gic_phandle),
            "interrupts": Property("interrupts", struct.pack("<II", 306, 1)),
        }
        dt.children["/device-tree/arm-io"].append(wifi_path)
        dt.children[wifi_path] = []

    # BCM2712 UARTA (onboard CYW43455 Bluetooth). Both Pi 5 DTBs specify SPI 276, level high.
    uarta_path = "/device-tree/arm-io/uarta"
    dt.nodes[uarta_path] = {
        "name": Property("name", b"uarta\x00"),
        "compatible": Property("compatible", b"brcm,bcm7271-uart\x00"),
        "reg": Property("reg", struct.pack("<QQ", 0x7d50c000, 0x20)),
        "interrupt-parent": Property("interrupt-parent", gic_phandle),
        "interrupts": Property("interrupts", struct.pack("<II", 308, 1)),
    }
    dt.children["/device-tree/arm-io"].append(uarta_path)
    dt.children[uarta_path] = []

    # BCM2712 SDHCI (microSD slot). Both Pi 5 DTBs specify SPI 273, level high.
    mmc0_path = "/device-tree/arm-io/mmc0"
    dt.nodes[mmc0_path] = {
        "name": Property("name", b"mmc0\x00"),
        "compatible": Property("compatible", b"brcm,bcm2712-sdhci\x00"),
        "reg": Property("reg", struct.pack("<QQ", 0xfff000, 0x260)),
        "interrupt-parent": Property("interrupt-parent", gic_phandle),
        "interrupts": Property("interrupts", struct.pack("<II", 305, 1)),
    }
    dt.children["/device-tree/arm-io"].append(mmc0_path)
    dt.children[mmc0_path] = []

    # BCM2712 VideoCore Property Mailbox. Both Pi 5 DTBs specify SPI 33, level high.
    mbox_path = "/device-tree/arm-io/mailbox"
    dt.nodes[mbox_path] = {
        "name": Property("name", b"mailbox\x00"),
        "compatible": Property("compatible", b"brcm,bcm2835-mbox\x00"),
        "reg": Property("reg", struct.pack("<QQ", 0x7c013880, 0x40)),
        "interrupt-parent": Property("interrupt-parent", gic_phandle),
        "interrupts": Property("interrupts", struct.pack("<II", 65, 1)),
    }
    dt.children["/device-tree/arm-io"].append(mbox_path)
    dt.children[mbox_path] = []

    # BCM2712 main gio L2 interrupt controller (PWR_GPIO). Both Pi 5 DTBs specify SPI 244, level high.
    gio_intc_path = "/device-tree/arm-io/gio-intc"
    dt.nodes[gio_intc_path] = {
        "name": Property("name", b"gio-intc\x00"),
        "compatible": Property("compatible", b"brcm,bcm7271-l2-intc\x00"),
        "reg": Property("reg", struct.pack("<QQ", 0x7d508400, 0x10)),
        "interrupt-parent": Property("interrupt-parent", gic_phandle),
        "interrupts": Property("interrupts", struct.pack("<II", 276, 1)),
    }
    dt.children["/device-tree/arm-io"].append(gio_intc_path)
    dt.children[gio_intc_path] = []

    # BCM2712 DMA40 channel 10 (HDMI audio). Both Pi 5 DTBs specify SPI 90, level high.
    dma10_path = "/device-tree/arm-io/dma10"
    dt.nodes[dma10_path] = {
        "name": Property("name", b"dma10\x00"),
        "compatible": Property("compatible", b"brcm,bcm2712-dma\x00"),
        "reg": Property("reg", struct.pack("<QQ", 0x10600, 0x600)),
        "interrupt-parent": Property("interrupt-parent", gic_phandle),
        "interrupts": Property("interrupts", struct.pack("<II", 122, 1)),
    }
    dt.children["/device-tree/arm-io"].append(dma10_path)
    dt.children[dma10_path] = []

    # BCM2712 HVS6 EOF L2 interrupt controller. Both Pi 5 DTBs specify SPI 97, level high.
    hvs_intc_path = "/device-tree/arm-io/hvs-intc"
    dt.nodes[hvs_intc_path] = {
        "name": Property("name", b"hvs-intc\x00"),
        "compatible": Property("compatible", b"brcm,bcm2711-l2-intc\x00"),
        "reg": Property("reg", struct.pack("<QQ", 0x7c502000, 0x30)),
        "interrupt-parent": Property("interrupt-parent", gic_phandle),
        "interrupts": Property("interrupts", struct.pack("<II", 129, 1)),
    }
    dt.children["/device-tree/arm-io"].append(hvs_intc_path)
    dt.children[hvs_intc_path] = []

    # BCM2712 AON HDMI0/HDMI1 HPD L2 interrupt controller. Both Pi 5 DTBs specify SPI 239, level high.
    hdmi_intc_path = "/device-tree/arm-io/hdmi-intc"
    dt.nodes[hdmi_intc_path] = {
        "name": Property("name", b"hdmi-intc\x00"),
        "compatible": Property("compatible", b"brcm,bcm2711-l2-intc\x00"),
        "reg": Property("reg", struct.pack("<QQ", 0x7d510600, 0x30)),
        "interrupt-parent": Property("interrupt-parent", gic_phandle),
        "interrupts": Property("interrupts", struct.pack("<II", 271, 1)),
    }
    dt.children["/device-tree/arm-io"].append(hdmi_intc_path)
    dt.children[hdmi_intc_path] = []

    # Stage-1 stores the firmware FDT it received in x0 here: <u64 pa, u64 totalsize>, both 0 if
    # x0 held no valid FDT. The kext (boot_device.cpp) reads the firmware's /chosen bootargs
    # (cmdline.txt of the boot partition) and /chosen/bootloader boot-mode from it to find the
    # startup drive.
    dt.put("/device-tree/chosen", "firmware-fdt", bytes(16))
    dt.put("/device-tree/chosen", "pi5-bluetooth-hcd", hcd_descriptor)
    if wifi_descriptor:
        dt.put("/device-tree/chosen", "pi5-wifi-firmware", wifi_descriptor)
    dt_blob, dt_offs = dt.serialize_indexed()
    serial_device = serial_device_offset(dt_blob, dt_offs["/device-tree/defaults/serial-device"])
    return dt_blob, dt_offs, serial_device, removed_util
