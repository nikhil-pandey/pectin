# P026 · AIR normalization can replace an unrelated call

[Tracker](../README.md) / [Open](README.md) · Correctness · Inherited from C · Present at `1172e4d`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `1172e4d`, a call to another function with a reference to
`air.normalize_function_constant_predicate.i8` in its deoptimization bundle was replaced with a predicate
conversion. The LLVM verifier accepts this input. Both C and Rust select users by instruction kind without
checking the callee. Preserve this behavior during migration and investigate separately.

## Mac verification

On December 27, 2026, at `67db4c3` on Apple silicon running macOS 27.3 (26C62), a focused probe added two
functions to the [specialization fixture](../../../tests/graphics/air-unit/specialization.ll). One called
the intrinsic directly. The other called `@other` and referenced the intrinsic only in its `deopt` bundle.
C and Rust each reduced both functions to a comparison against zero and a zero extension. Only the direct
call should change. Comparing C and Rust output alone misses the lost call and bundle.

## Next check

Compare a true call to the intrinsic with a call that only references it in an operand bundle. Verify that the
second call, its arguments and its bundle survive normalization. Check both the LLVM verifier and the resulting
call targets, since verification alone accepts the original example.

## Code and checks

- [`specialize.rs`](../../../crates/graphics-air/src/air2nir/specialize.rs)
- [`specialize.rs`](../../../crates/graphics-air/src/llvm/ir/specialize.rs)
- [`specialize_parity.inc`](https://github.com/nikhil-pandey/pectin/blob/2380d8a49de09b0d23792dacfe4c5f9d0801a72c/tests/graphics/reflect/specialize_parity.inc)
