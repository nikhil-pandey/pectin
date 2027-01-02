# P007 · GPU diagnostic leaked the first depth pipeline on partial failure

[Tracker](../README.md) / [Fixed](README.md) · Memory · Rust port · Landed in `0ba96e3`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

The C diagnostic at `20bc2cf` destroyed both shadow pipelines only in the success branch. A successful
`Depth` compilation followed by a failed `SampleDepth` compilation left the first pipeline’s shader buffers live.
In Rust the first pipeline falls out of scope when the second fails. Its destructor releases the pipeline.

The successful offline workload matched the C command dumps. That run did not force the second compilation to fail.

## Pending verification

Force only the second compilation to fail. Check that the first pipeline is destroyed exactly once and the
diagnostic still reports the original failure. Compare outstanding buffer counts on the Pi.

## Code and checks

- [`gpu_test.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tools/graphics/gpu_test/gpu_test.c)
- [`depth.rs`](../../../crates/tools-gpu-test/src/workload/depth.rs)
- [`device.rs`](../../../crates/tools-gpu-test/src/ffi/device.rs)
