# P032 · AIR imageblock stores could generate invalid instructions

[Tracker](../README.md) / [Fixed](README.md) · Correctness · Native correction · Landed in `c85ca96`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `479c35e`, Mesa rejected a five-lane implicit store, one-bit and eight-bit
values converted to float, three scalar coordinate operands and a vector mip level. Validate the shape before
constructing the affected instructions and use the existing unexpected-operands diagnostic. All seven cases
passed the debug validator with the corrected C implementation.

## How to verify

Run the seven invalid store cases through the debug validator. Check for the existing diagnostic and compare
accepted stores with the native lowering fixture.

## Code and checks

- [`imageblock.rs`](../../../crates/graphics-air/src/air2nir/imageblock.rs)
- [`imageblock_parity.inc`](../../../tests/graphics/reflect/imageblock_parity.inc)
