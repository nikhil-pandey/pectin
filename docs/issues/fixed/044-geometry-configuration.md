# P044 · Pipelines without geometry shaders copied unset fields

[Tracker](../README.md) / [Fixed](README.md) · Correctness · Rust port · Landed in `9d6b2a8`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

The C shader pipeline at `ab88ef7` copied geometry fields from Mesa even when
no geometry shader was present. Mesa 26.3.2 initializes only As, Ve and Vc in that case. Rust initializes
the whole configuration before the call. Unused geometry fields remain zero.

## Pending verification

Compare configurations for pipelines with and without geometry. Check the unused fields stay zero and that
a real layered draw and an ordinary draw on the Pi both render correctly.

## Code and checks

- [`mfv3d_shader.c`](https://github.com/nikhil-pandey/pectin/blob/8d8e538c2a1b663e9c849b82127b9189f8b888c3/graphics/v3d/mfv3d_shader.c)
- [`ffi.rs`](../../../crates/graphics-v3d/src/shader/ffi.rs)
- [`shader_parity.c`](https://github.com/nikhil-pandey/pectin/blob/8d8e538c2a1b663e9c849b82127b9189f8b888c3/tests/graphics/shader_parity.c)
