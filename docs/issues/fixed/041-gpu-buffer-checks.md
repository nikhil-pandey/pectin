# P041 · The GPU diagnostic could use an unavailable buffer mapping

[Tracker](../README.md) / [Fixed](README.md) · Memory · Rust port · Landed in `0ba96e3`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Pending |

At `ca71b5d`, several workloads dereference newly allocated buffers without
checking the handle or mapping, starting with the quad's vertices. Rust checks the handle, mapped capacity
and alignment before borrowing any words. An unusable mapping returns setup status 2. This is a safety
requirement for the port. Forcing a null mapping separately for the render target and the 96-byte vertex
buffer in a temporary offline bridge produced status 2 in both runs. No allocation failure has been
reproduced on hardware.

## Pending verification

Run the allocation and mapping probe on the Pi and verify normal readback. Check that any observed allocation
failure returns a setup error and leaves the device usable. Keep forced failures in the host bridge.

## Code and checks

- [`gpu_test.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tools/graphics/gpu_test/gpu_test.c)
- [`device.rs`](../../../crates/tools-gpu-test/src/ffi/device.rs)
- [`workload.rs`](../../../crates/tools-gpu-test/src/workload.rs)
