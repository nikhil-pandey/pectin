# P120 · Match the manual split-pass fixture to the renderer comparison ABI

[Tracker](../README.md) / [Fixed](README.md) · Build · Rust migration · Fixed at `4418589`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Host only |

The [manual fixture](../../../tests/graphics/test_mfrp_split.c) includes the compiler implementation.
The [comparison archive](../../../crates/graphics-compiler/README.md) supplies the decoder's format query
and expects a comparison-only callback flag and a different submit signature. At `3ef41bd` the default
include could link to that archive with mismatched types.

At `4418589` the fixture defines `PECTIN_COMPILER_COMPARISON` around the private include. Keep that
define paired with the comparison archive. The registered split and submission workloads keep their
existing build selections.

December 30, 2026 · Linux ARM64 · 26B131 target. The manual fixture linked with the decoder, comparison
archive, Mesa and LLVM. All project imports resolved. No draw capture or command validation ran.
