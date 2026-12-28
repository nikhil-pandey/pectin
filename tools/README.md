# Pectin tools

Run the examples from the repository root. The table shows which tools run on the Mac and which run on the Pi.

| Task | Where to start | What it does |
| --- | --- | --- |
| Prepare an external drive | [pectin-prepare](prepare/README.md) on an Apple silicon Mac | Guide a new installation or build the runtime without writing a drive. |
| Test a Pi 5 kernel | [pctl](lab/README.md) on the Mac | Stage, check and boot a trial kernel over SSH using a dedicated recovery SD setup. |
| Find, inspect or mount BOOT | [pectin-boot](storage/boot/README.md) on the Pi | List drives or read status without setup. Select a drive or use the current macOS drive. Mounting requires explicit setup. |
| Translate kernel instructions | [Host converter](../crates/tools-cpu-translate/src/main.rs) on the build Mac | The [kernel builder](../kernel/build.py) pipes file-backed instructions through the converter. It writes to standard output and needs no administrator privileges. |
| Adapt Rosetta 2 | [adapt.py](rosetta/adapt.py) on the Mac | The kernel build and the installer use it to prepare [Intel app support](../docs/rosetta.md). |
| Prepare the Intel system libraries | [libraries.py](rosetta/libraries.py) on the Mac | Makes the `Rosetta` folder for an [existing installation](../docs/rosetta.md#existing-installations). |
| Regenerate the boot logo | [boot_logo.swift](graphics/boot_logo.swift) on the Mac | Convert the [SVG wordmark](../assets/pectin.svg) to the boot image format. |
| Inspect a Metal library | [metallib.py](graphics/metallib.py) with Python 3 | Lists functions or architecture slices. Extraction writes files to the destination you choose. |
| Examine V3D command generation | [GPU test](#gpu-test) | The compiled test validates jobs on a Mac with `--offline`. Hardware mode submits jobs to the Pi GPU. |

## GPU test

On an Apple silicon Mac with the graphics build prerequisites, run `make gpu-test`. This builds the diagnostic
without running it. To encode and validate commands without contacting a GPU, run
`build/graphics/out/bin/pectin-gpu-test --offline`. The offline check requires no administrator privileges.
The optional `--air FILE` reads a serialized pipeline, defaulting to `air_pipeline.bin` when present.
Use only trusted output from [test_air2nir](../tests/graphics/test_air2nir.c) built with the same Mesa version.
Use `--dump DIR` to write a CLIF file for each render pass.

Without `--offline`, run the binary only on the Pi with the Pectin driver installed. It submits jobs using its
own offscreen buffers and reports pixel comparisons. It does not target the live framebuffer.
The [Rust workloads](../crates/tools-gpu-test/src/workload.rs) use the
[native device bridge](graphics/gpu_test/gpu_test_abi.c) and
[Mesa NIR builders](graphics/gpu_test/gpu_nir_abi.c). The [build](graphics/gpu_test/build.sh) also links the
[C command decoder](../tests/graphics/command_decoder.c) into the diagnostic. Keep it available when retiring
test references.

After the build, `make test-graphics` [compares the offline output and CLIF files](../tests/graphics.sh) with the
[C reference](graphics/gpu_test/gpu_test.c). The [Rust unit tests](../crates/tools-gpu-test/BUILD.bazel) cover
arguments and pixel calculations. See the [verification record](../docs/rust-migration.md#gpu-diagnostic-verification-evidence)
for pending Pi checks. Keep stdout writable. The [failed write](../docs/issues/open/002-gpu-output-failure.md)
aborted the Rust diagnostic on Linux ARM64 and a file size limit reproduced the panic on Apple silicon.

## Regenerate the boot logo

Edit [assets/pectin.svg](../assets/pectin.svg) on its opaque 3:2 canvas, then run `xcrun swift tools/graphics/boot_logo.swift`. The command replaces [platform/bcm2712/pectin.rle](../platform/bcm2712/pectin.rle) with a 336 × 224 image. Commit both files together. Manual and installer builds embed the RLE file directly.

## Inspect a Metal library

Use a local `.metallib` file you have permission to inspect. Both commands below read the file without extracting anything.

```sh
python3 tools/graphics/metallib.py list path/to/library.metallib
python3 tools/graphics/metallib.py slices path/to/library.metallib
```

`list` prints each function's name, shader type and size. `slices` reports the architectures in a multi-architecture file. A single-library file can produce no slice output.

## Contributing a tool

Group tools by subsystem, such as `graphics/` or `storage/`. Give a tool its own directory when it needs multiple files. Link it here and document where it runs, what it reads or changes, and which actions require administrator access. Keep local device identifiers and credentials out of the repository.
