# P058 · HEVC engine comparison linked two register writers under one name

[Tracker](../README.md) / [Fixed](README.md) · Test · Seen at `67db4c3` · Fixed in `2216efe`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

On December 27, 2026, the default Bazel run on Apple silicon with macOS 27.3 (26C62) passed 85 checks.
The linker rejected [engine_parity](../../../tests/hevc/BUILD.bazel) because both the C decoder's
[emit.c](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/media/hevc/lib/emit.c) and the [Rust commands archive](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/hevc-commands/src/ffi.rs)
defined `_hfe_registers`.

The [test-only decoder reference](https://github.com/nikhil-pandey/pectin/blob/df9f083f16d422a6e9317b9756ff7773773eb7fa/media/hevc/lib/BUILD.bazel) now compiles the C definition as
`reference_registers`, alongside its other renamed entry points. Rust keeps the public name. The production
archives and comparison assertions are unchanged. All 86 checks passed in each of the default, release and
native sanitizer profiles with test result reuse disabled.
