# P045 · A failed layered pipeline may retain compiled programs

[Tracker](../README.md) / [Open](README.md) · Memory · Inherited from C · Present at `ab88ef7`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Host only |

Early exits during geometry setup can retain a fragment or geometry
program. At `ab88ef7`, `rp_destroy_locked` destroys only successful variants. The shader translation preserves
that behavior. Reproduce with a failed layered pipeline and track ownership before changing cleanup.

## Next check

Fail each stage after the first program is created. Count retained programs before compilation and after
pipeline destruction, including retries. Require every successful intermediate program to have exactly one
owner and all outstanding counts to return to baseline after cleanup.

## Code and checks

- [`mfcs.c`](../../../graphics/compiler/mfcs.c)
- [`ffi.rs`](../../../crates/graphics-v3d/src/shader/ffi.rs)
- [`shader_parity.c`](../../../tests/graphics/shader_parity.c)
