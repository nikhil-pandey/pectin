"""Build the Pi kernel and prepare the files for the Swift disk writer."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
from zipfile import BadZipFile
import re
import shutil
import subprocess
import sys

import layout
import progress
import restore
import sources

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from graphics.metal.notices import verify_notices
from kernel.image import verify_boot_files
from rosetta import adapt

# The runtime build skips these comparison sources and dormant files.
# Match exact paths so new files are included. Remove an entry in the same change
# that restores a production caller, including a header or generator dependency.
NON_RUNTIME_SOURCES = {
    "crates/driver-block/src/block": {"tests.rs"},
    "crates/driver-block/src/gpt": {"tests.rs"},
    "crates/driver-bluetooth/src/hcd": {"tests.rs"},
    "crates/driver-camera/src": {"tests.rs"},
    "crates/driver-display/src": {"tests.rs"},
    "crates/driver-display/src/scanout": {"tests.rs"},
    "crates/driver-display/src/scanout/tests": {"hdr.rs"},
    "crates/driver-ethernet/src/gem": {"tests.rs"},
    "crates/driver-ethernet/src/ring": {"tests.rs"},
    "crates/driver-gpu/src": {"tests.rs"},
    "crates/driver-nvme/src": {"tests.rs"},
    "crates/driver-power/src": {"tests.rs"},
    "crates/driver-rtc/src": {"tests.rs"},
    "crates/driver-rtc/src/tests": {"firmware.rs"},
    "crates/driver-sdhci/src": {"tests.rs"},
    "crates/driver-sdhci/src/command": {"tests.rs"},
    "crates/driver-sdhci/src/transfer": {"tests.rs"},
    "crates/driver-sensors/src/fan": {"tests.rs"},
    "crates/driver-serial/src/queue": {"tests.rs"},
    "crates/driver-storage/src/firmware": {"tests.rs"},
    "crates/driver-usb/src/bridge": {"tests.rs"},
    "crates/driver-wifi/src": {"tests.rs"},
    "crates/graphics-air/src": {"reflect_test.rs"},
    "crates/graphics-compiler/src/compiler_ffi": {"comparison.rs"},
    "crates/graphics-compiler/src/pass_ffi": {"comparison.rs"},
    "crates/graphics-compiler/src/shadow_ffi": {"comparison.rs"},
    "crates/graphics-compositor/comparison": {
        "batch_ffi.rs", "mod.rs", "picture_ffi.rs", "rings_ffi.rs", "schedule_ffi.rs", "stage_ffi.rs",
        "submission_ffi.rs", "validation_ffi.rs",
    },
    "crates/graphics-metal/src/draw_ffi": {"comparison.rs"},
    "crates/graphics-metal/src/integral": {"tests.rs"},
    "crates/graphics-metal/src/slice": {"tests.rs"},
    "crates/graphics-metal/src/transfer_ffi": {"comparison.rs"},
    "crates/graphics-metal/src/vertex_ffi": {"comparison.rs"},
    "crates/graphics-v3d/src": {"diagnostic.rs", "iokit_test.rs"},
    "crates/graphics-v3d/src/diagnostic": {"pipeline.rs", "render.rs"},
    "crates/graphics-v3d/src/shader/nir": {"prepared_test.rs"},
    "crates/hevc-bitstream/src/pace": {"tests.rs"},
    "crates/hevc-decoder/src": {"contexts.rs"},
    "crates/hevc-layout/src": {"tests.rs"},
    "crates/hevc-videotoolbox/src": {"provider_test.rs"},
    "crates/hevc-videotoolbox/src/comparison": {"client.rs", "kept.rs", "kernel.rs"},
    "crates/kernel-el1/native": {"el1_bindings.c"},
    "crates/kernel-el1/src": {"host.rs", "tests.rs"},
    "crates/kernel-el1/src/gic": {"tests.rs"},
    "crates/kernel-el1/src/scalar": {"tests.rs"},
    "crates/kernel-el2/src": {"host.rs"},
    "crates/kernel-el2/src/firmware": {"tests.rs"},
    "crates/kernel-keystore/src/journal": {"tests.rs"},
    "crates/platform-rp1/src/firmware/header": {"tests.rs"},
    "crates/tools-cpu-translate/native": {"host_abi.c"},
    "crates/tools-device-tree/src/tree": {"tests.rs"},
    "crates/tools-device-tree/src/usb": {"tests.rs"},
    "crates/tools-image-builder/src": {"tests.rs"},
    "drivers/audio": {"record_loan.hpp", "volume.hpp"},
    "drivers/bluetooth": {"h4.hpp"},
    "drivers/display": {"ddc_wire.hpp", "record_pair.hpp", "sink_caps.hpp", "sink_handshake.hpp"},
    "drivers/gpio": {"requests.hpp"},
    "drivers/gpu": {"page_arena.hpp"},
    "drivers/i2c": {"transaction.hpp"},
    "drivers/power": {"cpu_dvfs_governor.hpp", "cpu_report.hpp", "pmic.hpp", "pwrbtn_bcm2712.hpp"},
    "drivers/rtc": {"pmic_clock.hpp", "rtc_bcm2712.hpp"},
    "drivers/sensors": {"fan_control.hpp", "smc_keys.hpp"},
    "drivers/serial": {"line.hpp", "queue.hpp"},
    "drivers/spi": {"ssi.hpp"},
    "drivers/storage": {"block_io.hpp"},
    "drivers/storage/nvme": {"controller.hpp", "host_memory.hpp", "pages.hpp", "queue.hpp", "smart.hpp"},
    "drivers/video": {"check.h", "hevc_check.c", "hevc_layout.c", "hevc_regs.c"},
    "drivers/wifi": {"wifi_native_scan_worker.cpp"},
    "graphics/compiler": {
        "air2nir.c", "air_bc.c", "air_math.c", "air_metadata.h", "air_reflect.c", "air_stitch.c", "mfcs.c",
        "mfcs_zstd_stubs.c", "texel_fetch.h", "texture_access.h",
    },
    "graphics/compositor": {"hdr_backdrop_match.h", "mfws.c", "stage_damage.inc", "stream.c"},
    "graphics/metal": {"heap_cache.h", "integral.h"},
    "graphics/metal/packaging": {"slice.cpp", "slice.hpp"},
    "graphics/metal/shaders": {"compile.cpp", "link.py", "recipes.hpp"},
    "graphics/v3d": {
        "mfv3d_cl.h", "mfv3d_device.c", "mfv3d_iokit.c", "mfv3d_job.c", "mfv3d_offline.c", "mfv3d_shader.c",
    },
    "kernel/interfaces": {"gen_pwrbtn_kpi.py"},
    "kernel/runtime": {"freeze_probe.cpp", "freeze_probe.hpp"},
    "kernel/shim": {"el2.c", "power.h", "sampling.h"},
    "kernel/translation": {
        "a76.h", "complex_float.h", "controller.c", "el1_shim.c", "flag_sites.h", "flagm.h", "float_path.c",
        "gic.h", "host.c", "lanes.h", "rounding.h", "saved_state.h", "scalar.h", "unaligned.c", "unaligned.h",
        "x86_float.h",
    },
    "media/hevc/lib": {"check.c", "check.h", "decoder.c", "emit.c", "hevcfe.h", "internal.h", "params.c", "slice.c"},
    "media/hevc/plugin": {"hook.c"},
    "media/hevc/src": {
        "engine.c", "engine.h", "hevc_uapi.h", "kept.c", "kept.h", "kern.h", "kern_v3d.c", "pace.c", "pace.h",
        "provider.c", "provider.h", "sand.c", "sand.h", "software.c", "software.h",
    },
    "platform/bcm2712": {"board_identity.hpp"},
    "tools/rosetta": {"hook.c"},
}


def product_files(runtime):
    for folder in ["BOOT", "Library/GPUBundles/PectinMetal.bundle"]:
        for item in sorted((runtime / folder).rglob("*")):
            if item.is_symlink():
                raise ValueError(f"Unexpected link in runtime: {item}")
            if item.is_file():
                yield item
    yield from adapt.translators(runtime / "Library/Apple/usr")


def receipt(runtime, build):
    return {"format": 5, "build": build,
            "sha256": {str(p.relative_to(runtime)): sources.digest(p) for p in product_files(runtime)}}


def verify(runtime, build):
    with progress.activity("Checking runtime files"):
        result = receipt(runtime, build)
    manifest = runtime / "installer.json"
    if not manifest.is_file() or json.loads(manifest.read_bytes()) != result:
        raise ValueError("Expected an intact universal installer runtime for this macOS build. Rebuild with ./pectin-prepare build")
    boot = runtime / "BOOT"
    verify_boot_files(boot)

    bundle = runtime / "Library/GPUBundles/PectinMetal.bundle"
    verify_notices(bundle)
    subprocess.run(["/usr/bin/codesign", "--verify", "--strict", "--all-architectures", bundle], check=True)

    def fingerprint(path, arch):
        text = subprocess.check_output(["/usr/bin/codesign", "-dvvv", "--arch", arch, path],
                                       stderr=subprocess.STDOUT, text=True)
        return bytes.fromhex(re.search(r"^CDHash=([0-9a-f]{40})$", text, re.M)[1])

    normal = (boot / "kernel_2712.img").read_bytes()
    logo = (ROOT / "platform/bcm2712/pectin.rle").read_bytes()
    if not logo or logo not in normal[:0x6000]:
        raise ValueError("Missing pectin boot wordmark")
    if any((boot / name).exists() for name in ("restore.raw", "setup.img", "setup.txt")):
        raise ValueError("Unexpected first-boot installer files")
    usr = runtime / "Library/Apple/usr"
    for arch in ["arm64", "arm64e"] + ["x86_64"] * bool(adapt.translators(usr)):
        if fingerprint(bundle, arch) not in normal:
            raise ValueError("The kernel and Metal plug-in do not match")
    for path in adapt.translators(usr):
        if fingerprint(path, "arm64") not in normal:
            raise ValueError("The kernel and Rosetta do not match")
    if usr.is_dir() and any(os.readlink(usr / "libexec/oah" / name) != "/usr/libexec/rosetta/" + name for name in adapt.LINKS):
        raise ValueError("Unexpected link in Rosetta")


def source_key(build, intel):
    h = hashlib.sha256(build.encode() + b" with Intel apps" * intel)
    for recipe in [build + ".json", "prepare.py", "sources.py", "restore.py"]:
        h.update(Path(__file__).with_name(recipe).read_bytes())
    # Source builds extract IM4P members before compiling the runtime. Keep
    # per-drive GPT, BOOT and write planning inputs out of the runtime key.
    for name in ["BUILD.bazel", "Cargo.toml", "src/main.rs", "src/restore.rs"]:
        h.update((ROOT / "crates/tools-installer" / name).read_bytes())
    h.update((ROOT / "config/config.txt").read_bytes())
    # The native Wi-Fi verifier generates wifi_native_wcl_addrs.ld for the driver link.
    h.update((ROOT / "tests/wifi/verify_wifi_native_wcl.py").read_bytes())
    for name in [".bazelversion", "MODULE.bazel", "MODULE.bazel.lock", "BUILD.bazel", "REPO.bazel",
                 "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "tools/freestanding.py"]:
        h.update((ROOT / name).read_bytes())
    for directory in ["third_party", "graphics", "media", "drivers", "platform", "kernel", "tools/rosetta",
                      "crates/driver-audio", "crates/driver-block", "crates/driver-bluetooth",
                      "crates/driver-camera", "crates/driver-display",
                      "crates/driver-ethernet", "crates/driver-gpio", "crates/driver-gpu", "crates/driver-hevc",
                      "crates/driver-i2c", "crates/driver-i2c-timing",
                      "crates/driver-nvme", "crates/driver-nvram", "crates/driver-power",
                      "crates/driver-rtc", "crates/driver-sdhci", "crates/driver-sensors", "crates/driver-serial",
                      "crates/driver-serial-stream", "crates/driver-spi", "crates/driver-storage",
                      "crates/driver-usb", "crates/driver-wifi",
                      "crates/graphics-air", "crates/graphics-compiler", "crates/graphics-compositor",
                      "crates/graphics-layout", "crates/graphics-metal", "crates/graphics-v3d",
                      "crates/hevc-bitstream", "crates/hevc-decoder",
                      "crates/hevc-layout", "crates/hevc-registers", "crates/hevc-videotoolbox",
                      "crates/kernel-a76", "crates/kernel-el1", "crates/kernel-el2",
                      "crates/kernel-io-pages", "crates/kernel-iokit",
                      "crates/kernel-keystore", "crates/kernel-runtime", "crates/platform-bcm2712",
                      "crates/platform-firmware", "crates/platform-mailbox", "crates/platform-mailbox-channel",
                      "crates/platform-pcie", "crates/platform-rp1",
                      "crates/rosetta-hook", "crates/tools-cpu-translate", "crates/tools-device-tree",
                      "crates/tools-image-builder", "crates/tools-kernel-pack"]:
        for path in sorted(Path(directory).rglob("*")):
            if any(p in ("__pycache__", ".DS_Store") for p in path.parts):
                continue
            if path.name in NON_RUNTIME_SOURCES.get(str(path.parent), ()):
                continue
            if path.is_file():
                h.update(str(path).encode() + b"\0" + path.read_bytes())
    h.update(Path("Makefile").read_bytes())
    h.update((ROOT / "LICENSE").read_bytes())
    return h.hexdigest()


def compile_runtime(directory, build, intel):
    inputs = directory / "inputs"
    runtime = ROOT / "build/output"
    with progress.activity("Checking runtime sources"):
        key = source_key(build, intel)
    stamp = runtime / "sources.sha256"
    if stamp.is_file() and stamp.read_text() == key:
        verify(runtime, build)
        print("Reusing verified installation runtime")
        return runtime
    sources.runtime(inputs, intel=intel)
    shutil.copyfile(ROOT / "tools/prepare" / (build + ".json"), inputs / "reference.json")
    log = directory / "build.log"
    with log.open("w") as stream, progress.activity("Compiling pectin"):
        result = subprocess.run(["/usr/bin/make", "runtime",
                                 "PECTIN_INPUTS=" + str(inputs), "PECTIN_SETUP=1"],
                                stdout=stream, stderr=subprocess.STDOUT)
    if result.returncode:
        raise ValueError(f"Compilation failed. See {log}")
    (runtime / "installer.json").write_text(json.dumps(receipt(runtime, build), indent=2))
    verify(runtime, build)
    stamp.write_text(key)
    return runtime


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--build", required=True)
    parser.add_argument("--ipsw", type=Path, required=True)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--size", type=int)
    parser.add_argument("--account")
    parser.add_argument("--auto-login", action="store_true")
    parser.add_argument("--ssh", action="store_true")
    parser.add_argument("--ssh-key", type=Path)
    parser.add_argument("--hdmi-boot", choices=layout.HDMI_BOOTS, default="logo")
    parser.add_argument("--uart-log", choices=layout.UART_LOGS, default="brief")
    parser.add_argument("--uart-console", choices=layout.UART_CONSOLES, default="debug")
    parser.add_argument("--fan-curve", choices=layout.FAN_CURVES, default="default")
    parser.add_argument("--intel-apps", action="store_true")
    parser.add_argument("--runtime", type=Path)
    args = parser.parse_args()
    if args.auto_login and not args.account:
        parser.error("--auto-login requires --account NAME")
    if args.ssh_key and (not args.account or not args.ssh):
        parser.error("--ssh-key requires --account NAME and --ssh")
    if args.hdmi_boot == "verbose" and args.uart_log == "verbose":
        parser.error("--hdmi-boot verbose cannot be combined with --uart-log verbose (use firmware, brief, or off)")
    if args.uart_log == "off" and args.uart_console == "header":
        parser.error("--uart-console header requires UART logging to be enabled")
    if args.build != "26B131" or os.geteuid() == 0:
        raise ValueError("Expected a supported release and an unprivileged user")
    if args.intel_apps and args.runtime and not adapt.translators(args.runtime / "Library/Apple/usr"):
        raise ValueError("This runtime does not support Intel apps. Rebuild it with ./pectin-prepare build --intel-apps")
    if sys.version_info < (3, 11):
        raise ValueError("Install Python 3.11 or newer with Homebrew.")
    if args.runtime is None and any(c in str(ROOT) for c in " ,"):
        raise ValueError("Use a checkout path without commas or spaces for the runtime compiler")
    directory = ROOT / "build/prepare" / args.build
    directory.mkdir(exist_ok=True, parents=True)
    with (directory / "building.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        restore.unpack(args.ipsw, args.build, directory, intel=bool(args.size and args.intel_apps),
                       prebuilt=args.runtime is not None)
        if args.runtime:
            runtime = args.runtime.resolve()
            verify(runtime, args.build)
        else:
            runtime = compile_runtime(directory, args.build, args.intel_apps)
        print(f"Verified installer runtime: {runtime}", flush=True)
        if args.size:
            print("Preparing a direct-boot macOS drive image…", flush=True)
            sources.helper(directory)
            layout.assemble(args.work, directory, runtime, args.size, args.account,
                            auto_login=args.auto_login, ssh=args.ssh, ssh_key=args.ssh_key,
                            hdmi_boot=args.hdmi_boot, uart_log=args.uart_log,
                            uart_console=args.uart_console, fan_curve=args.fan_curve,
                            intel=args.intel_apps, prebuilt=args.runtime is not None)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, BadZipFile, subprocess.CalledProcessError) as error:
        sys.exit(f"Preparation failed: {error}")
