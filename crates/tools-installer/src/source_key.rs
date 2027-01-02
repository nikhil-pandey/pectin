//! Fingerprint the source build in the order used by tools/prepare/prepare.py.
//! An explicit prebuilt runtime uses its own receipt and never enters here.

use crate::sha256::{self, contents};
use std::fs;
use std::io::{self, Error, Write};
use std::path::Path;

// Preserve the order of the runtime trees. Within each tree sort by path
// components, as in sorted(Path(directory).rglob("*")).
const TREES: &[&str] = &[
    "third_party",
    "graphics",
    "media",
    "drivers",
    "platform",
    "kernel",
    "tools/rosetta",
    "crates/driver-audio",
    "crates/driver-block",
    "crates/driver-bluetooth",
    "crates/driver-camera",
    "crates/driver-display",
    "crates/driver-ethernet",
    "crates/driver-gpio",
    "crates/driver-gpu",
    "crates/driver-hevc",
    "crates/driver-i2c",
    "crates/driver-i2c-timing",
    "crates/driver-nvme",
    "crates/driver-nvram",
    "crates/driver-power",
    "crates/driver-rtc",
    "crates/driver-sdhci",
    "crates/driver-sensors",
    "crates/driver-serial",
    "crates/driver-serial-stream",
    "crates/driver-spi",
    "crates/driver-storage",
    "crates/driver-usb",
    "crates/driver-wifi",
    "crates/graphics-air",
    "crates/graphics-compiler",
    "crates/graphics-compositor",
    "crates/graphics-layout",
    "crates/graphics-metal",
    "crates/graphics-v3d",
    "crates/hevc-bitstream",
    "crates/hevc-layout",
    "crates/hevc-registers",
    "crates/hevc-videotoolbox",
    "crates/kernel-a76",
    "crates/kernel-el1",
    "crates/kernel-el2",
    "crates/kernel-io-pages",
    "crates/kernel-iokit",
    "crates/kernel-keystore",
    "crates/kernel-runtime",
    "crates/platform-bcm2712",
    "crates/platform-firmware",
    "crates/platform-mailbox",
    "crates/platform-mailbox-channel",
    "crates/platform-pcie",
    "crates/platform-rp1",
    "crates/rosetta-hook",
    "crates/tools-cpu-translate",
    "crates/tools-device-tree",
    "crates/tools-image-builder",
    "crates/tools-kernel-pack",
];

// Exclude only exact comparison, offline and dormant paths. Remove a path
// here when it gains a production consumer, including through a header.
const NON_RUNTIME_SOURCES: &[&str] = &[
    "crates/driver-audio/src/format/tests.rs",
    "crates/driver-audio/src/loan/tests.rs",
    "crates/driver-audio/src/volume/tests.rs",
    "crates/driver-block/src/block/tests.rs",
    "crates/driver-block/src/gpt/tests.rs",
    "crates/driver-bluetooth/src/hcd/tests.rs",
    "crates/driver-bluetooth/src/tests.rs",
    "crates/driver-camera/src/tests.rs",
    "crates/driver-camera/src/uvc/tests.rs",
    "crates/driver-display/src/scanout/tests.rs",
    "crates/driver-display/src/scanout/tests/hdr.rs",
    "crates/driver-display/src/scanout/tests/planes.rs",
    "crates/driver-display/src/tests.rs",
    "crates/driver-display/src/tests/ddc.rs",
    "crates/driver-display/src/tests/edid.rs",
    "crates/driver-display/src/tests/hotplug.rs",
    "crates/driver-display/src/tests/kms.rs",
    "crates/driver-ethernet/src/gem/tests.rs",
    "crates/driver-ethernet/src/ring/tests.rs",
    "crates/driver-ethernet/src/tests.rs",
    "crates/driver-gpio/src/tests.rs",
    "crates/driver-gpu/src/tests.rs",
    "crates/driver-gpu/src/tests/allocation.rs",
    "crates/driver-gpu/src/tests/diagnostics.rs",
    "crates/driver-hevc/src/identity/tests.rs",
    "crates/driver-i2c/src/tests.rs",
    "crates/driver-nvme/src/tests.rs",
    "crates/driver-nvme/src/tests/controller.rs",
    "crates/driver-power/src/button/tests.rs",
    "crates/driver-power/src/led/tests.rs",
    "crates/driver-power/src/tests.rs",
    "crates/driver-rtc/src/tests.rs",
    "crates/driver-rtc/src/tests/firmware.rs",
    "crates/driver-sdhci/src/bus/tests.rs",
    "crates/driver-sdhci/src/command/tests.rs",
    "crates/driver-sdhci/src/tests.rs",
    "crates/driver-sdhci/src/transfer/tests.rs",
    "crates/driver-sensors/src/fan/tests.rs",
    "crates/driver-serial/src/queue/tests.rs",
    "crates/driver-serial/src/tests.rs",
    "crates/driver-spi/src/tests.rs",
    "crates/driver-storage/src/firmware/tests.rs",
    "crates/driver-usb/src/bridge/tests.rs",
    "crates/driver-usb/src/handoff/tests.rs",
    "crates/driver-wifi/src/tests.rs",
    "crates/driver-wifi/src/tests/sdio.rs",
    "crates/graphics-air/src/bc_reference.rs",
    "crates/graphics-air/src/bc_test.rs",
    "crates/graphics-air/src/llvm/fixtures.rs",
    "crates/graphics-air/src/llvm/scripted.rs",
    "crates/graphics-air/src/nir/math/control.rs",
    "crates/graphics-air/src/nir/math/reference.rs",
    "crates/graphics-air/src/nir/math/reference/float.rs",
    "crates/graphics-air/src/nir/math/reference/integer.rs",
    "crates/graphics-air/src/nir/math/reference/remainder.rs",
    "crates/graphics-air/src/nir/math/reference/trig.rs",
    "crates/graphics-air/src/nir/math/workload.rs",
    "crates/graphics-air/src/nir/math/workload/cases.rs",
    "crates/graphics-air/src/reflect/reference.rs",
    "crates/graphics-air/src/reflect/reference/inspection.rs",
    "crates/graphics-air/src/reflect_test.rs",
    "crates/graphics-air/src/stitch/ffi/inspection.rs",
    "crates/graphics-air/src/stitch/ffi/tests.rs",
    "crates/graphics-air/src/stitch/ffi/tests/reply.rs",
    "crates/graphics-air/src/test_air_stitch.rs",
    "crates/graphics-air/src/zstd_stubs/tests.rs",
    "crates/graphics-compiler/src/compiler_ffi/comparison.rs",
    "crates/graphics-compiler/src/pass_ffi/comparison.rs",
    "crates/graphics-compiler/src/shadow_ffi/comparison.rs",
    "crates/graphics-compiler/src/texture/access/tests.rs",
    "crates/graphics-compositor/src/batch/tests.rs",
    "crates/graphics-compositor/src/color_nir/test_ffi.rs",
    "crates/graphics-compositor/src/color_nir/test_ffi/cases.rs",
    "crates/graphics-compositor/src/color_nir/test_ffi/reference.rs",
    "crates/graphics-compositor/src/compositor/tests.rs",
    "crates/graphics-compositor/src/damage_ffi/tests.rs",
    "crates/graphics-compositor/src/display/tests.rs",
    "crates/graphics-compositor/src/draw_plan/records_test.rs",
    "crates/graphics-compositor/src/draw_plan/tests.rs",
    "crates/graphics-compositor/src/drawing/render_test.rs",
    "crates/graphics-compositor/src/drawing/tests.rs",
    "crates/graphics-compositor/src/drawing_ffi/failure_test.rs",
    "crates/graphics-compositor/src/drawing_ffi/keys_test.rs",
    "crates/graphics-compositor/src/drawing_ffi/parameters_test.rs",
    "crates/graphics-compositor/src/flight/tests.rs",
    "crates/graphics-compositor/src/geometry/tests.rs",
    "crates/graphics-compositor/src/order/tests.rs",
    "crates/graphics-compositor/src/order_ffi/access/tests.rs",
    "crates/graphics-compositor/src/picture/tests.rs",
    "crates/graphics-compositor/src/pipeline/tests.rs",
    "crates/graphics-compositor/src/pool/tests.rs",
    "crates/graphics-compositor/src/recording/tests.rs",
    "crates/graphics-compositor/src/rings/tests.rs",
    "crates/graphics-compositor/src/runtime/tests.rs",
    "crates/graphics-compositor/src/scanout/tests.rs",
    "crates/graphics-compositor/src/schedule/tests.rs",
    "crates/graphics-compositor/src/stage/tests.rs",
    "crates/graphics-compositor/src/storage/tests.rs",
    "crates/graphics-compositor/src/stream_ffi/tests.rs",
    "crates/graphics-compositor/src/stream_ffi/tests/darwin.rs",
    "crates/graphics-compositor/src/stream_test.rs",
    "crates/graphics-compositor/src/submission/tests.rs",
    "crates/graphics-compositor/src/unit.rs",
    "crates/graphics-compositor/src/upload_ffi/planes/tests.rs",
    "crates/graphics-compositor/src/validation/presentation/tests.rs",
    "crates/graphics-compositor/src/validation/tests.rs",
    "crates/graphics-metal/src/archive.rs",
    "crates/graphics-metal/src/bitmap_ffi/tests.rs",
    "crates/graphics-metal/src/desktop_ffi/tests.rs",
    "crates/graphics-metal/src/diagnostics/tests.rs",
    "crates/graphics-metal/src/draw_ffi/tests.rs",
    "crates/graphics-metal/src/encoder_ffi/tests.rs",
    "crates/graphics-metal/src/heap/tests.rs",
    "crates/graphics-metal/src/integral_ffi/tests.rs",
    "crates/graphics-metal/src/layer_ffi/tests.rs",
    "crates/graphics-metal/src/pixels_ffi/tests.rs",
    "crates/graphics-metal/src/raster/tests.rs",
    "crates/graphics-metal/src/slice/tests.rs",
    "crates/graphics-metal/src/transfer/tests.rs",
    "crates/graphics-metal/src/vertex_ffi/tests.rs",
    "crates/graphics-v3d/src/device_test.rs",
    "crates/graphics-v3d/src/device_test/compiler.rs",
    "crates/graphics-v3d/src/device_test/compute.rs",
    "crates/graphics-v3d/src/device_test/compute_packets.rs",
    "crates/graphics-v3d/src/device_test/counters.rs",
    "crates/graphics-v3d/src/device_test/packets.rs",
    "crates/graphics-v3d/src/device_test/texture.rs",
    "crates/graphics-v3d/src/diagnostic.rs",
    "crates/graphics-v3d/src/diagnostic/device.rs",
    "crates/graphics-v3d/src/diagnostic/pipeline.rs",
    "crates/graphics-v3d/src/diagnostic/render.rs",
    "crates/graphics-v3d/src/iokit/sys/tests.rs",
    "crates/graphics-v3d/src/iokit_test.rs",
    "crates/graphics-v3d/src/offline_ffi/failures.rs",
    "crates/graphics-v3d/src/offline_ffi/tests.rs",
    "crates/graphics-v3d/src/shader/nir/prepared_test.rs",
    "crates/graphics-v3d/src/shader/tests.rs",
    "crates/graphics-v3d/test_support/packet_bindings.rs",
    "crates/hevc-bitstream/src/commands.rs",
    "crates/hevc-bitstream/src/contexts.rs",
    "crates/hevc-bitstream/src/decoder_test.rs",
    "crates/hevc-bitstream/src/decoder_test/contexts.rs",
    "crates/hevc-bitstream/src/decoder_test/fifo.rs",
    "crates/hevc-bitstream/src/decoder_test/samples.rs",
    "crates/hevc-bitstream/src/generate_contexts.rs",
    "crates/hevc-bitstream/src/pace/tests.rs",
    "crates/hevc-layout/src/outputs.rs",
    "crates/hevc-layout/src/tests.rs",
    "crates/hevc-videotoolbox/src/engine/tests.rs",
    "crates/hevc-videotoolbox/src/engine/tests/iokit.rs",
    "crates/hevc-videotoolbox/src/ffi/tests.rs",
    "crates/hevc-videotoolbox/src/kernel_test.rs",
    "crates/hevc-videotoolbox/src/kernel_test/iokit.rs",
    "crates/hevc-videotoolbox/src/provider_test.rs",
    "crates/hevc-videotoolbox/src/provider_test/framework.rs",
    "crates/hevc-videotoolbox/src/provider_test/session.rs",
    "crates/hevc-videotoolbox/src/provider_test/workload.rs",
    "crates/hevc-videotoolbox/src/sand_test.rs",
    "crates/hevc-videotoolbox/src/sand_test/guarded.rs",
    "crates/hevc-videotoolbox/src/sand_test/timing.rs",
    "crates/hevc-videotoolbox/src/software_test.rs",
    "crates/hevc-videotoolbox/src/software_test/framework.rs",
    "crates/kernel-el1/src/gic/tests.rs",
    "crates/kernel-el1/src/mac_test.rs",
    "crates/kernel-el1/src/mac_test/arithmetic.rs",
    "crates/kernel-el1/src/mac_test/complex_float.rs",
    "crates/kernel-el1/src/mac_test/native.rs",
    "crates/kernel-el1/src/mac_test/probe.rs",
    "crates/kernel-el1/src/mac_test/x86_float.rs",
    "crates/kernel-el1/src/qemu.rs",
    "crates/kernel-el1/src/qemu/device_memory.rs",
    "crates/kernel-el1/src/qemu/emulation.rs",
    "crates/kernel-el1/src/qemu/emulation/complex.rs",
    "crates/kernel-el1/src/qemu/emulation/forms.rs",
    "crates/kernel-el1/src/qemu/emulation/native.rs",
    "crates/kernel-el1/src/qemu/emulation/workers.rs",
    "crates/kernel-el1/src/qemu/fast_path.rs",
    "crates/kernel-el1/src/qemu/fast_path/native.rs",
    "crates/kernel-el1/src/qemu/fast_path/reference.rs",
    "crates/kernel-el1/src/scalar/tests.rs",
    "crates/kernel-el1/src/tests.rs",
    "crates/kernel-el2/src/firmware/tests.rs",
    "crates/kernel-el2/src/qemu_entry.rs",
    "crates/kernel-keystore/src/journal/tests.rs",
    "crates/platform-bcm2712/src/identity/tests.rs",
    "crates/platform-mailbox-channel/src/channel/simulation.rs",
    "crates/platform-mailbox/src/tests.rs",
    "crates/platform-pcie/src/tests.rs",
    "crates/platform-rp1/src/boot/tests.rs",
    "crates/platform-rp1/src/endpoint/tests.rs",
    "crates/platform-rp1/src/firmware/header/tests.rs",
    "crates/platform-rp1/src/msi/tests.rs",
    "crates/rosetta-hook/src/probe.rs",
    "crates/rosetta-hook/src/probe/darwin.rs",
    "crates/rosetta-hook/src/probe/execution.rs",
    "crates/rosetta-hook/src/probe/linux.rs",
    "crates/rosetta-hook/src/probe/native.rs",
    "crates/rosetta-hook/src/tests.rs",
    "crates/tools-device-tree/src/tree/tests.rs",
    "crates/tools-device-tree/src/usb/tests.rs",
    "crates/tools-image-builder/src/logo.rs",
    "crates/tools-image-builder/src/tests.rs",
    "drivers/wifi/wifi_native_scan_worker.cpp",
    "graphics/compiler/mfcs.c",
    "graphics/compiler/texel_fetch.h",
    "graphics/compiler/texture_access.h",
    "graphics/metal/shaders/link.py",
    "graphics/v3d/mfv3d_cl.h",
    "graphics/v3d/mfv3d_job.c",
    "kernel/interfaces/gen_pwrbtn_kpi.py",
    "kernel/runtime/freeze_probe.cpp",
    "kernel/runtime/freeze_probe.hpp",
];

fn walk(out: &mut impl Write, root: &Path, directory: &Path) -> io::Result<()> {
    let mut entries = fs::read_dir(root.join(directory))?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_unstable_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name();
        if name == "__pycache__" || name == ".DS_Store" {
            continue;
        }
        let relative = directory.join(name);
        let kind = entry.file_type()?;
        if kind.is_dir() {
            walk(out, root, &relative)?;
            continue;
        }
        // Follow links to regular files, but never descend through a link.
        if !kind.is_file() && !(kind.is_symlink() && entry.path().is_file()) {
            continue;
        }
        let name = relative
            .to_str()
            .ok_or_else(|| Error::other("non-UTF-8 runtime source name"))?;
        if !NON_RUNTIME_SOURCES.contains(&name) {
            out.write_all(name.as_bytes())?;
            out.write_all(&[0])?;
            contents(out, &entry.path())?;
        }
    }
    Ok(())
}

fn sources(out: &mut impl Write, root: &Path, build: &str, intel: bool) -> io::Result<()> {
    out.write_all(build.as_bytes())?;
    if intel {
        out.write_all(b" with Intel apps")?;
    }
    contents(
        out,
        &root.join("tools/prepare").join(format!("{build}.json")),
    )?;
    // The fixed inputs contribute only their bytes. Keep per-drive GPT,
    // settings and write planning out of a reusable runtime fingerprint.
    for file in [
        "tools/prepare/prepare.py",
        "tools/prepare/sources.py",
        "tools/prepare/restore.py",
        "crates/tools-installer/BUILD.bazel",
        "crates/tools-installer/Cargo.toml",
        "crates/tools-installer/src/main.rs",
        "crates/tools-installer/src/downloads.rs",
        "crates/tools-installer/src/products.rs",
        "crates/tools-installer/src/restore.rs",
        "crates/tools-installer/src/sha256.rs",
        "crates/tools-installer/src/source_key.rs",
        "config/config.txt",
        // Generates the Wi-Fi driver linker's address file.
        "tests/wifi/verify_wifi_native_wcl.py",
        ".bazelversion",
        "MODULE.bazel",
        "MODULE.bazel.lock",
        "BUILD.bazel",
        "REPO.bazel",
        "Cargo.toml",
        "Cargo.lock",
        "rust-toolchain.toml",
        "tools/freestanding.py",
    ] {
        contents(out, &root.join(file))?;
    }
    for directory in TREES {
        walk(out, root, Path::new(directory))?;
    }
    contents(out, &root.join("Makefile"))?;
    contents(out, &root.join("LICENSE"))
}

pub(crate) fn fingerprint(root: &str, build: &str, mode: &str) -> io::Result<String> {
    crate::check_build(build)?;
    let intel = crate::intel_apps(mode)?;
    sha256::digest(|out| sources(out, Path::new(root), build, intel))
}
