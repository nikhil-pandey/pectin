# P026 · AIR normalization can replace an unrelated call

[Tracker](../README.md) / [Open](README.md) · Correctness · Inherited from C · Present at `1172e4d`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `1172e4d`, a call to another function with a reference to
`air.normalize_function_constant_predicate.i8` in its deoptimization bundle was replaced with a predicate
conversion. The LLVM verifier accepts this input. Both C and Rust select users by instruction kind without
checking the callee. Preserve this behavior during migration and investigate separately.

## Next check

Compare a true call to the intrinsic with a call that only references it in an operand bundle. Verify that the
second call, its arguments and its bundle survive normalization. Check both the LLVM verifier and the resulting
call targets, since verification alone accepts the original example.

## Code and checks

- [`specialize.rs`](../../../crates/graphics-air/src/air2nir/specialize.rs)
- [`specialize.rs`](../../../crates/graphics-air/src/llvm/ir/specialize.rs)
- [`specialize_parity.inc`](../../../tests/graphics/reflect/specialize_parity.inc)
