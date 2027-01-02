# P033 · AIR SIMD lowering accepted incompatible operand widths

[Tracker](../README.md) / [Fixed](README.md) · Correctness · Native correction · Landed in `934fb84`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `0071066`, an eight-bit integer operand with a floating-point SIMD
suffix reached an unsupported Mesa float conversion. The optimized reference emitted an invalid shader.
Check the operand and any shuffle fill value before conversion. Keep the one-bit predicate path and the
existing unsupported-operation diagnostics. The corrected C and Rust paths matched all 12 width checks.

## How to verify

Repeat the width checks, including the shuffle fill value and one-bit predicate control. Verify that unsupported
float conversions stop before builder emission.

## Code and checks

- [`simd.rs`](../../../crates/graphics-air/src/air2nir/simd.rs)
- [`simd_parity.inc`](https://github.com/nikhil-pandey/pectin/blob/2380d8a49de09b0d23792dacfe4c5f9d0801a72c/tests/graphics/reflect/simd_parity.inc)
