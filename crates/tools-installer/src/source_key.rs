//! Fingerprint the source build in the order used by tools/prepare/prepare.py.
//! An explicit prebuilt runtime uses its own receipt and never enters here.

use std::fs::{self, File};
use std::io::{self, Error, Write};
use std::path::Path;
use std::process::{Command, Stdio};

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
    "crates/hevc-decoder",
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
    "crates/driver-block/src/block/tests.rs",
    "crates/driver-block/src/gpt/tests.rs",
    "crates/driver-bluetooth/src/hcd/tests.rs",
    "crates/driver-camera/src/tests.rs",
    "crates/driver-display/src/scanout/tests.rs",
    "crates/driver-display/src/scanout/tests/hdr.rs",
    "crates/driver-display/src/tests.rs",
    "crates/driver-ethernet/src/gem/tests.rs",
    "crates/driver-ethernet/src/ring/tests.rs",
    "crates/driver-gpu/src/tests.rs",
    "crates/driver-nvme/src/tests.rs",
    "crates/driver-power/src/tests.rs",
    "crates/driver-rtc/src/tests.rs",
    "crates/driver-rtc/src/tests/firmware.rs",
    "crates/driver-sdhci/src/command/tests.rs",
    "crates/driver-sdhci/src/tests.rs",
    "crates/driver-sdhci/src/transfer/tests.rs",
    "crates/driver-sensors/src/fan/tests.rs",
    "crates/driver-serial/src/queue/tests.rs",
    "crates/driver-storage/src/firmware/tests.rs",
    "crates/driver-usb/src/bridge/tests.rs",
    "crates/driver-wifi/src/tests.rs",
    "crates/graphics-air/src/reflect_test.rs",
    "crates/graphics-compiler/src/compiler_ffi/comparison.rs",
    "crates/graphics-compiler/src/pass_ffi/comparison.rs",
    "crates/graphics-compiler/src/shadow_ffi/comparison.rs",
    "crates/graphics-compositor/comparison/batch_ffi.rs",
    "crates/graphics-compositor/comparison/mod.rs",
    "crates/graphics-compositor/comparison/picture_ffi.rs",
    "crates/graphics-compositor/comparison/rings_ffi.rs",
    "crates/graphics-compositor/comparison/schedule_ffi.rs",
    "crates/graphics-compositor/comparison/stage_ffi.rs",
    "crates/graphics-compositor/comparison/submission_ffi.rs",
    "crates/graphics-compositor/comparison/validation_ffi.rs",
    "crates/graphics-metal/src/archive.rs",
    "crates/graphics-metal/src/draw_ffi/comparison.rs",
    "crates/graphics-metal/src/integral/tests.rs",
    "crates/graphics-metal/src/slice/tests.rs",
    "crates/graphics-metal/src/transfer_ffi/comparison.rs",
    "crates/graphics-metal/src/vertex_ffi/comparison.rs",
    "crates/graphics-v3d/src/diagnostic.rs",
    "crates/graphics-v3d/src/diagnostic/device.rs",
    "crates/graphics-v3d/src/diagnostic/pipeline.rs",
    "crates/graphics-v3d/src/diagnostic/render.rs",
    "crates/graphics-v3d/src/iokit_test.rs",
    "crates/graphics-v3d/src/shader/nir/prepared_test.rs",
    "crates/hevc-bitstream/src/generate_contexts.rs",
    "crates/hevc-bitstream/src/pace/tests.rs",
    "crates/hevc-decoder/src/contexts.rs",
    "crates/hevc-layout/src/tests.rs",
    "crates/hevc-videotoolbox/src/comparison/client.rs",
    "crates/hevc-videotoolbox/src/comparison/kept.rs",
    "crates/hevc-videotoolbox/src/comparison/kernel.rs",
    "crates/hevc-videotoolbox/src/provider_test.rs",
    "crates/kernel-el1/native/el1_bindings.c",
    "crates/kernel-el1/src/gic/tests.rs",
    "crates/kernel-el1/src/host.rs",
    "crates/kernel-el1/src/scalar/tests.rs",
    "crates/kernel-el1/src/tests.rs",
    "crates/kernel-el2/src/firmware/tests.rs",
    "crates/kernel-keystore/src/journal/tests.rs",
    "crates/platform-rp1/src/firmware/header/tests.rs",
    "crates/tools-cpu-translate/native/host_abi.c",
    "crates/tools-device-tree/src/tree/tests.rs",
    "crates/tools-device-tree/src/usb/tests.rs",
    "crates/tools-image-builder/src/logo.rs",
    "crates/tools-image-builder/src/tests.rs",
    "drivers/audio/record_loan.hpp",
    "drivers/audio/volume.hpp",
    "drivers/bluetooth/h4.hpp",
    "drivers/display/ddc_wire.hpp",
    "drivers/display/record_pair.hpp",
    "drivers/display/sink_caps.hpp",
    "drivers/display/sink_handshake.hpp",
    "drivers/gpio/requests.hpp",
    "drivers/gpu/page_arena.hpp",
    "drivers/i2c/transaction.hpp",
    "drivers/power/cpu_dvfs_governor.hpp",
    "drivers/power/cpu_report.hpp",
    "drivers/power/pmic.hpp",
    "drivers/power/pwrbtn_bcm2712.hpp",
    "drivers/rtc/pmic_clock.hpp",
    "drivers/rtc/rtc_bcm2712.hpp",
    "drivers/sensors/fan_control.hpp",
    "drivers/sensors/smc_keys.hpp",
    "drivers/serial/line.hpp",
    "drivers/serial/queue.hpp",
    "drivers/spi/ssi.hpp",
    "drivers/storage/block_io.hpp",
    "drivers/storage/nvme/controller.hpp",
    "drivers/storage/nvme/host_memory.hpp",
    "drivers/storage/nvme/pages.hpp",
    "drivers/storage/nvme/queue.hpp",
    "drivers/storage/nvme/smart.hpp",
    "drivers/video/check.h",
    "drivers/video/hevc_check.c",
    "drivers/video/hevc_layout.c",
    "drivers/video/hevc_regs.c",
    "drivers/wifi/wifi_native_scan_worker.cpp",
    "graphics/compiler/air2nir.c",
    "graphics/compiler/air_bc.c",
    "graphics/compiler/air_math.c",
    "graphics/compiler/air_metadata.h",
    "graphics/compiler/air_reflect.c",
    "graphics/compiler/air_stitch.c",
    "graphics/compiler/mfcs.c",
    "graphics/compiler/mfcs_zstd_stubs.c",
    "graphics/compiler/texel_fetch.h",
    "graphics/compiler/texture_access.h",
    "graphics/compositor/hdr_backdrop_match.h",
    "graphics/compositor/mfws.c",
    "graphics/compositor/stage_damage.inc",
    "graphics/compositor/stream.c",
    "graphics/metal/heap_cache.h",
    "graphics/metal/integral.h",
    "graphics/metal/packaging/slice.cpp",
    "graphics/metal/packaging/slice.hpp",
    "graphics/metal/shaders/compile.cpp",
    "graphics/metal/shaders/link.py",
    "graphics/metal/shaders/recipes.hpp",
    "graphics/v3d/mfv3d_cl.h",
    "graphics/v3d/mfv3d_device.c",
    "graphics/v3d/mfv3d_iokit.c",
    "graphics/v3d/mfv3d_job.c",
    "graphics/v3d/mfv3d_offline.c",
    "graphics/v3d/mfv3d_shader.c",
    "kernel/interfaces/gen_pwrbtn_kpi.py",
    "kernel/runtime/freeze_probe.cpp",
    "kernel/runtime/freeze_probe.hpp",
    "kernel/shim/el2.c",
    "kernel/shim/power.h",
    "kernel/shim/sampling.h",
    "kernel/translation/a76.h",
    "kernel/translation/complex_float.h",
    "kernel/translation/controller.c",
    "kernel/translation/el1_shim.c",
    "kernel/translation/flag_sites.h",
    "kernel/translation/flagm.h",
    "kernel/translation/float_path.c",
    "kernel/translation/gic.h",
    "kernel/translation/host.c",
    "kernel/translation/lanes.h",
    "kernel/translation/rounding.h",
    "kernel/translation/saved_state.h",
    "kernel/translation/scalar.h",
    "kernel/translation/unaligned.c",
    "kernel/translation/unaligned.h",
    "kernel/translation/x86_float.h",
    "media/hevc/lib/check.c",
    "media/hevc/lib/check.h",
    "media/hevc/lib/decoder.c",
    "media/hevc/lib/emit.c",
    "media/hevc/lib/hevcfe.h",
    "media/hevc/lib/internal.h",
    "media/hevc/lib/params.c",
    "media/hevc/lib/slice.c",
    "media/hevc/plugin/hook.c",
    "media/hevc/src/engine.c",
    "media/hevc/src/engine.h",
    "media/hevc/src/hevc_uapi.h",
    "media/hevc/src/kept.c",
    "media/hevc/src/kept.h",
    "media/hevc/src/kern.h",
    "media/hevc/src/kern_v3d.c",
    "media/hevc/src/pace.c",
    "media/hevc/src/pace.h",
    "media/hevc/src/provider.c",
    "media/hevc/src/provider.h",
    "media/hevc/src/sand.c",
    "media/hevc/src/sand.h",
    "media/hevc/src/software.c",
    "media/hevc/src/software.h",
    "platform/bcm2712/board_identity.hpp",
    "platform/bcm2712/property_frame.hpp",
    "tools/rosetta/hook.c",
];

fn contents(out: &mut impl Write, path: &Path) -> io::Result<()> {
    let mut file = File::open(path)
        .map_err(|error| Error::new(error.kind(), format!("{}: {error}", path.display())))?;
    io::copy(&mut file, out)?;
    Ok(())
}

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
    if build.is_empty() || !build.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return Err(Error::other("invalid macOS build"));
    }
    let intel = crate::intel_apps(mode)?;
    // Stream the same ordered bytes into the host SHA-256 tool used by the
    // graphics build. Always close stdin and reap the child on a read error.
    let mut child = Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let sent = sources(
        &mut child.stdin.take().expect("piped stdin"),
        Path::new(root),
        build,
        intel,
    );
    let result = child.wait_with_output()?;
    sent?;
    if !result.status.success() {
        return Err(Error::other(format!(
            "shasum failed with {}",
            result.status
        )));
    }
    let text = str::from_utf8(&result.stdout).map_err(Error::other)?;
    let key = text.split_ascii_whitespace().next().unwrap_or_default();
    if key.len() != 64 || !key.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(Error::other("invalid source fingerprint"));
    }
    Ok(key.to_owned())
}
