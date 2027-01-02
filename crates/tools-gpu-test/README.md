# GPU test

On an Apple silicon Mac with the graphics build prerequisites, run `make gpu-test` from the repository root.
This builds the diagnostic without running it. To encode and validate commands without contacting a GPU, run
`build/graphics/out/bin/pectin-gpu-test --offline`. The offline check requires no administrator privileges.
The optional `--air FILE` reads a serialized pipeline, defaulting to `air_pipeline.bin` when present.
Use only trusted output from [the AIR survey](../graphics-air/src/survey/quad.rs) built with the same Mesa version.
Use `--dump DIR` to write a CLIF file for each render pass.

Without `--offline`, run the binary only on the Pi with the Pectin driver installed. It submits jobs using its
own offscreen buffers and reports pixel comparisons. It does not target the live framebuffer.
The [entry point](src/ffi.rs) sets line buffering before argument parsing and starts the watchdog with
the backend's uptime clock. The [Rust workloads](src/workload.rs) use [V3D directly](../graphics-v3d/src/diagnostic.rs) for mapped buffers,
surface layout, texture transfers, [pipeline ownership](../graphics-v3d/src/diagnostic/pipeline.rs) and
[stationary render jobs](../graphics-v3d/src/diagnostic/render.rs). The [device owner](../graphics-v3d/src/diagnostic/device.rs)
opens the offline or IOKit backend, reports the device identity, allocates the probe buffer and releases scratch
buffers before the final counter query. The [native probe](native/gpu_test_abi.c) checks the kernel record
layout and keeps signal recovery in a single C frame. On a signal fault,
the launcher leaves the faulting mapping alone and exits before submission. The
[image transfers](../graphics-v3d/src/tiling.rs) call Mesa's tiled load and store operations directly.

The [launcher](native/build.sh) builds the ARM64 workload library and the
[`assemble-gpu-test` host command](src/assemble.rs) with Bazel. The command compiles Mesa's decoder
and both the 4.2 and 7.1 CLIF dumpers. It archives them with the
[packet and QPU adapter](../graphics-v3d/native/decoder_abi.c) for reuse by the
[offline suite](../../tests/graphics.sh). The diagnostic already owns its Rust backend. The final link
uses the four native V3D adapter objects from the renderer build and the Mesa and IOKit libraries.

The [shader programs](src/ffi/nir/stages.rs) choose all stages, attributes, varyings and compute operations.
Each [Rust builder](src/ffi/nir.rs) borrows one stack slot for the lifetime of its shader handles.
The [V3D builder](../graphics-v3d/src/nir_builder.rs) calls Mesa to initialize the shader and uses
the [cache reader](../graphics-v3d/src/shader/serialization.rs) for trusted serialized input.
The [shared adapter](../graphics-v3d/native/fixture_abi.c) checks layouts and exposes the inline NIR operations.
Rust reads the component count from each definition before selecting a channel or requesting its write mask.
V3D takes ownership of the completed roots. Each job calls the independent
[Rust command decoder](../graphics-v3d/src/decoder.rs) for its validation counts and CLIF dump.
The decoder uses all 14 ASTC block sizes from the shared graphics layout and also checks the
[depth bounds cases](../graphics-compiler/src/mfcs_test/depth.rs).

After the build, `make test-graphics` [compares the offline output and CLIF files](../../tests/graphics.sh) with the
[offline reference](src/reference.rs). The comparison translates `tools/graphics/gpu_test/gpu_test.c`
at `4d922388` into separate [job inputs](src/reference/jobs.rs), [depth and stencil passes](src/reference/depth.rs),
[compute submissions](src/reference/compute.rs) and [shader programs](src/ffi/nir/reference.rs). Both executables
use the same device interface, Mesa primitives, signal recovery and decoder. The reference accepts only offline
operation. Hardware readback and pixel checks remain in the installed diagnostic.

The [Rust unit tests](BUILD.bazel) cover
arguments and pixel calculations. See the [verification record](../../docs/rust-migration.md#gpu-diagnostic-verification-evidence)
for pending Pi checks. Keep stdout writable. The [failed write](../../docs/issues/open/002-gpu-output-failure.md)
aborted the Rust diagnostic on Linux ARM64 and a file size limit reproduced the panic on Apple silicon.
