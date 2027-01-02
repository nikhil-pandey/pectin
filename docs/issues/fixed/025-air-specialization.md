# P025 · AIR specialization could reuse operands or erase a call twice

[Tracker](../README.md) / [Fixed](README.md) · Correctness · Native correction · Landed in `9ae9698`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `1172e4d`, short metadata records could reuse stale operands and invalid
predicate records reached a node-only LLVM API. Check lengths and node types before reading. Truncate wide
integer metadata explicitly to the low 64 bits used by release LLVM and check full array lengths. Repeated
uses in a single call could erase it twice. Keep the 64-use cap and process each call once. Check cast shapes
before calling LLVM and skip identity replacements that return the call itself in unreachable code. These
cases violate LLVM API requirements. All 572 baseline comparisons matched after the corrections.

## How to verify

Check short and malformed metadata, wide integers, repeated users and identity replacements. Verify the resulting
module after specialization and compare valid output. Track [operand bundles](../open/026-operand-bundles.md) separately.

## Code and checks

- [`specialize.rs`](../../../crates/graphics-air/src/air2nir/specialize.rs)
- [`specialize.rs`](../../../crates/graphics-air/src/llvm/ir/specialize.rs)
- [`specialize_parity.inc`](https://github.com/nikhil-pandey/pectin/blob/2380d8a49de09b0d23792dacfe4c5f9d0801a72c/tests/graphics/reflect/specialize_parity.inc)
