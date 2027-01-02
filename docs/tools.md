# Pectin tools

Run the examples from the repository root. The table shows which tools run on the Mac, Linux controller or Pi.

| Task | Where to start | What it does |
| --- | --- | --- |
| Prepare an external drive | [pectin-prepare](../tools/prepare/README.md) on an Apple silicon Mac | Guide a new installation or build the runtime without writing a drive. |
| Manage lab Pis and check the running OS | [pctl](../crates/tools-lab/README.md#set-up-the-controller) on a Mac or Linux controller | [Save a Pi](../crates/tools-lab/README.md#save-a-pi) with `pctl init`, list saved Pis with `pctl hosts` and check one with `pctl status`. Use `pctl hosts --ssh` for OpenSSH aliases. |
| Follow a boot, monitor macOS or test a kernel | [pctl logs -f](../crates/tools-lab/README.md#follow-a-boot) on the controller | Record UART and [macOS measurements](../crates/tools-lab/README.md#monitor-macos-on-the-pi) in one journal. Stage recovery files with [pctl prepare](../crates/tools-lab/README.md#prepare-the-files-on-the-mac) on a Mac, then run [kernel trials](../crates/tools-lab/README.md#run-a-trial) from either platform. |
| Check instructions, storage and the expansion header | [Pi diagnostics](../crates/tools-pi/README.md) built on a Mac | Use `instructions`, `raw-read`, `nvme-smart` and `header-io` during the final hardware pass. |
| Find, inspect or mount BOOT | [pectin-boot](../tools/storage/boot/README.md) on the Pi | List drives or read status without setup. Select a drive or use the current macOS drive. Mounting requires explicit setup. |
| Translate kernel instructions | [Host converter](../crates/tools-cpu-translate/README.md) on the build Mac | Translate file-backed instruction spans during the kernel build. |
| Generate the Wi-Fi debug ioctl header | [Wi-Fi driver](../crates/driver-wifi/README.md#debug-station) on a Mac or Linux controller | Build `//crates/driver-wifi:debug_ioctl_header` for the public version 6 interface. |
| Generate power button driver bindings | [Kernel build tool](../crates/tools-kernel-pack/README.md) on the build Mac | Check IOHIDEventService overrides against AppleVirtualPlatformButtons, then generate the driver linker definitions and shared HID method slots. Linux can generate compile-only placeholders. |
| Plan source downloads, fingerprint runtime inputs and prepare the installation | [Installer tool](../crates/tools-installer/README.md) on the build Mac | Order pinned downloads, hash fresh runtime products and generate the format 5 receipt, generate both GPT copies, bind BOOT to the system UUID, apply logging, serial console and fan choices, and order the drive writes. |
| Prepare the Apple device tree | [Device tree builder](../crates/tools-device-tree/README.md) on the build Mac | Apply board settings and locate each property for Stage 1. |
| Pack the boot image | [Image builder](../crates/tools-image-builder/README.md) on the build Mac | Encode the 26B131 boot record, write the radio handoffs, reserve the serial slot, generate transfer instructions and stream aligned payloads. |
| Adapt Rosetta 2 | [adapt.py](../tools/rosetta/adapt.py) on the Mac | The kernel build and the installer use it to prepare [Intel app support](rosetta.md). |
| Prepare the Intel system libraries | [libraries.py](../tools/rosetta/libraries.py) on the Mac | Makes the `Rosetta` folder for an [existing installation](rosetta.md#existing-installations). |
| Regenerate the boot logo | [boot_logo.swift](../tools/graphics/boot_logo.swift) with AppKit and Bazelisk on the Mac | Convert the [SVG wordmark](../assets/pectin.svg) to the boot image format. |
| Build Metal shaders and slices | [Metal build tools](../crates/graphics-metal/README.md) on the build Mac | The graphics build runs `compile-fixed` for V3D programs and `prepare-slice` for the renderer archives, links, resources, arm64e intermediate and universal merge. |
| Inspect a Metal library | [metallib.py](../tools/graphics/metallib.py) with Python 3 and Bazelisk | Lists functions or architecture slices. Extraction writes files to the destination you choose. |
| Generate HEVC context tables | [contexts.py](../tools/hevc/contexts.py) with Python 3, Bazelisk and Clang | The [Rust generator](../crates/hevc-bitstream/README.md) checks the pinned HM-16.22 header and writes [154 CABAC rows](../crates/hevc-bitstream/src/cabac.rs) as a Rust module to standard output. |
| Generate V3D packet bindings | [Mesa packet bindings](../crates/graphics-v3d/README.md#mesa-packet-bindings) on a Mac or Linux host | Bazel runs `//crates/graphics-v3d:packet_bindings` to derive Rust records and native layout checks for the V3D comparisons. |
| Examine V3D command generation | [GPU test](../crates/tools-gpu-test/README.md) | `make gpu-test` runs `assemble-gpu-test` to build the decoder and diagnostic. The compiled test validates jobs on a Mac with `--offline`. Hardware mode submits jobs to the Pi GPU. |

## Regenerate the boot logo

Edit [assets/pectin.svg](../assets/pectin.svg) on its opaque 3:2 canvas, then run `xcrun swift tools/graphics/boot_logo.swift`. The command replaces [platform/bcm2712/pectin.rle](../platform/bcm2712/pectin.rle) with a 336 × 224 image. Commit both files together. Manual and installer builds embed the RLE file directly.

The command builds [`//crates/tools-image-builder:boot-logo`](../crates/tools-image-builder/src/logo.rs)
locally. AppKit draws the pixels. Rust checks opacity and encodes the palette and runs.

## Inspect a Metal library

Use a local `.metallib` file you have permission to inspect. Both commands below read the file without extracting anything.

```sh
python3 tools/graphics/metallib.py list path/to/library.metallib
python3 tools/graphics/metallib.py slices path/to/library.metallib
```

`list` prints each function's name, shader type and size. `slices` reports the architectures in a multi-architecture file. A single-library file can produce no slice output.

The launcher builds [`//crates/graphics-metal:metallib`](../crates/graphics-metal/src/archive.rs) locally.
Use `extract FILE NAME OUT.bc` for one function or `extract-all FILE DIRECTORY` for all bitcode and type files.
Extraction uses `/usr/bin/shasum` to check embedded hashes. Bulk extraction rejects names containing a slash.

## Contributing a tool

Follow the [repository layout](rust-migration.md#repository-layout). Put a new standalone tool in
`crates/tools-<name>/` and link its README here. Document where it runs, what it reads or changes, and
which actions require administrator access. Keep local device identifiers and credentials out of the repository.
