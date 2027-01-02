# Pectin Rosetta hook

The [freestanding translator](src/lib.rs) replaces instructions as Rosetta emits them. The
[assembly hook](../../tools/rosetta/hook.S) calls the Rust `hook` entry and supplies `append` for buffer growth.
The undefined instruction marks for EL1 emulation come from Cam396's Project Malum. See the
[acknowledgments](../../ACKNOWLEDGMENTS.md) and [license](../../third_party/licenses/cam396.txt).

## Host checks

`bazelisk test //crates/rosetta-hook:tests` includes the [instruction history checks](src/tests.rs) and the
[replacement workload](src/probe.rs) ported from
[`tests/cpu/rosetta_hook.c` at d3a24cc5](https://github.com/nikhil-pandey/pectin/blob/d3a24cc5/tests/cpu/rosetta_hook.c).
The workload compares the translator with independent masks across 12 instruction groups and 10 million random
words. It checks marked instructions against the [EL1 decoder](../kernel-el1/src/float.rs) directly in Rust.

On ARM64 Linux and macOS, the [execution checks](src/probe/execution.rs) continue the same random stream and
compare register contents and flags with EL1 emulation. The [native helper](../../tests/cpu/rosetta_native.c)
manages the executable page, instruction cache and SIGILL context. The
[assembly runner](../../tests/cpu/rosetta_execute.S) loads and records all 32 vector registers. The probe
restores the previous SIGILL disposition before releasing the page.
