# P011 · V3D shader uploads now check rounded sizes and mappings

[Tracker](../README.md) / [Fixed](README.md) · Memory · Rust port · Landed in `9d6b2a8`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

At `ab88ef7`, the shader uploader checked the buffer handle before copying code. The Rust uploader also checks
the 64-byte prefetch padding, the allocator’s 4 KiB rounding limit, the mapped pointer and the available capacity.
It returns failure if the complete padded upload cannot fit.

The normal offline shader workload passed. No invalid mapping or oversized shader was required for that run.

## Pending verification

Check rejected sizes before allocation and exercise missing and short mappings on a host. On the Pi check that
normal shader uploads, synchronization and cleanup still succeed under memory pressure.

## Code and checks

- [`mfv3d_shader.c`](https://github.com/nikhil-pandey/pectin/blob/8d8e538c2a1b663e9c849b82127b9189f8b888c3/graphics/v3d/mfv3d_shader.c)
- [`mesa.rs`](../../../crates/graphics-v3d/src/shader/mesa.rs)
- [`shader_parity.c`](https://github.com/nikhil-pandey/pectin/blob/8d8e538c2a1b663e9c849b82127b9189f8b888c3/tests/graphics/shader_parity.c)
