# P119 · Restore the ASTC query to the standalone GPU diagnostic

[Tracker](../README.md) / [Fixed](README.md) · Build · Rust migration · Fixed at `58f8b5a`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `30c0a82` the [job exports](../../../crates/graphics-v3d/src/job_ffi.rs) limited `mf_format_block`
to the standalone V3D library and compiler comparisons. The [diagnostic](../../../crates/tools-gpu-test/native/build.sh)
uses a hosted V3D library and links a [command decoder](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/graphics/command_decoder.c) that
needs ASTC block dimensions. The renderer alone does not need that symbol.

## Code and checks

December 30, 2026 · Linux ARM64 · 26B131 target. At `5dd277d` the partial Darwin ARM64 diagnostic
link had one unresolved project name, `_mf_format_block`. At `58f8b5a` the diagnostic feature supplies it.
The Linux link with Mesa and the decoder passed, as did the Darwin links with diagnostics off and on.
The Darwin check used IOKit declarations and allowed external library symbols. Keep the decoder in future
link checks when narrowing renderer exports. No GPU workload ran.
