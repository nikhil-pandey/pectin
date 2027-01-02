# P120 · Match the manual split-pass fixture to the renderer comparison ABI

[Tracker](../README.md) / [Fixed](README.md) · Build · Rust migration · Fixed at `4418589`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Host only |

The [original fixture](https://github.com/nikhil-pandey/pectin/blob/0a6d21911430ced6fe3f181f303a728c29b4ee04/tests/graphics/test_mfrp_split.c) included the compiler implementation.
The [comparison archive](../../../crates/graphics-compiler/README.md) supplied the decoder's format query
and expected a comparison-only callback flag and a different submit signature. At `3ef41bd` the default
include could link to that archive with mismatched types.

At `4418589` the fixture defined `PECTIN_COMPILER_COMPARISON` around the private include.

December 30, 2026 · Linux ARM64 · 26B131 target. The manual fixture linked with the decoder, comparison
archive, Mesa and LLVM. All project imports resolved. No draw capture or command validation ran.

January 2, 2027 · The [Rust workload](../../../crates/graphics-compiler/src/pipeline_test/split.rs)
now links its own capture archive. The [offline backend](../../../crates/graphics-v3d/src/offline_ffi/capture.rs)
records each submission in Rust. The share and submit definitions have been common to production and
comparisons since `4f584496`. No test-specific function pointer replacement remains in this client.
