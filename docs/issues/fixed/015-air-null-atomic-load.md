# P015 · Null atomic loads reached Mesa with invalid shapes

[Tracker](../README.md) / [Fixed](README.md) · Correctness · Rust port · Landed in `b6d78d2`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `735551f`, null loads of `<17 x i32>` or `i24` reached Mesa builders with invalid
vector lengths or element widths. Debug Mesa rejected them. Rust checks the shape before building a zero value.
Checked the diagnostics for 68 unsupported shapes and reran the 3,672-case atomic comparison.

## How to verify

Check that invalid types take the unsupported-load diagnostic before zero construction. Compare supported types
with the [atomic workload](../../rust-migration.md#compiler-verification-evidence) and run the debug validator.

## Code and checks

- [`atomic.rs`](../../../crates/graphics-air/src/air2nir/pointer/atomic.rs)
- [`atomic.rs`](../../../crates/graphics-air/src/nir/atomic.rs)
