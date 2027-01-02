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
compare register contents and flags with EL1 emulation. The [Rust runner](src/probe/native.rs) replaces
[`rosetta_native.c` at 9d60886b](https://github.com/nikhil-pandey/pectin/blob/9d60886b/tests/cpu/rosetta_native.c).
It owns a private 16 KiB mapping and the process's SIGILL disposition. Only the first 1,024 bytes can hold probe
instructions. The [assembly runner](../../tests/cpu/rosetta_execute.S) loads and records all 32 vector registers.

[macOS](src/probe/darwin.rs) uses `MAP_JIT`, per-thread write protection and `sys_icache_invalidate`.
[Linux](src/probe/linux.rs) switches the page from read/write to read/execute and calls `__clear_cache`.
The signal handler checks that the saved PC points to an aligned instruction in the probe region. Linux also
checks the first extension record for `FPSIMD_MAGIC`. The handler calls the Rust emulator directly, merges
its flags into FPSR and advances the saved PC by four bytes. The runner restores the previous SIGILL disposition
before releasing the page.
