# P008 · A partial AIR load leaked the surviving shader graph

[Tracker](../README.md) / [Fixed](README.md) · Memory · Rust port · Landed in `0ba96e3`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Host only |

When the optional AIR pipeline contained one readable shader and one unreadable shader, the C diagnostic at
`20bc2cf` could return without freeing the graph that had loaded. The Rust loader frees any graph returned by Mesa
when either deserialization fails. This applies before pipeline compilation.

The ordinary comparison used no optional AIR file. Passing valid paired shaders also leaves this path untested.

## How to verify

Independently fail the vertex and fragment loads on a host. Check that the surviving graph is released, no
pipeline is submitted and the optional workload reports the expected skip.

## Code and checks

- [`gpu_test.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tools/graphics/gpu_test/gpu_test.c)
- [`device.rs`](../../../crates/tools-gpu-test/src/ffi/device.rs)
