# P040 · Threadgroup offset loads could overrun a temporary vector

[Tracker](../README.md) / [Fixed](README.md) · Memory · Native correction · Landed in `3f65c62`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `e9054f9`, Mesa accepted a synthetic eight-component, 32-bit load
from the threadgroup offset table. UBSan stopped at the fifth write in `place_tg_buffers`, which used a
four-element temporary. Size the temporary for `NIR_MAX_VEC_COMPONENTS` before translating the slot check.
The corrected C pass and the Rust path passed Mesa validation and UBSan. AIR normally emits scalar loads.
No hardware failure has been observed.

## How to verify

Compare the synthetic eight-component case with the common scalar load. Require the same offset sequence
without a UBSan report and validate both graphs with Mesa.

## Code and checks

- [`mfcs.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c)
- [`variant.rs`](../../../crates/graphics-compiler/src/compiler/variant.rs)
- [`test_grid.c`](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/graphics/test_grid.c)
