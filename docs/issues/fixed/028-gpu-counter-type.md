# P028 · The C GPU diagnostic referenced a removed counter type

[Tracker](../README.md) / [Fixed](README.md) · Build · Native correction · Landed in `20bc2cf`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

The tool at `423e26b` fails to compile because the final counter query uses the
removed `struct mf_iokit_devinfo`. Use `PectinGpuInfo` from `drivers/gpu/jobs.h`, the same 136-byte record as
`mf_iokit.info`. After this type correction the native offline workload completed on Linux ARM64 with the
patched Mesa build, a test image UUID, scripted IOKit and no optional AIR file. It produced 11 CLIF dumps.

## How to verify

Build the C reference and run the offline workload. Compare its output and all 11 CLIF files with Rust.
[Output failure handling](../open/002-gpu-output-failure.md) is tracked independently.

## Code and checks

- [`gpu_test.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tools/graphics/gpu_test/gpu_test.c)
- [`jobs.h`](../../../drivers/gpu/jobs.h)
- [`graphics.sh`](../../../tests/graphics.sh)
