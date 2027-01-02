# Pectin EL1 compatibility

The freestanding archive handles EL1 exceptions on Cortex-A76. It shares the arithmetic, scalar floating-point
and complex-number logic with the Apple Silicon workloads. The native floating-point runners live in
[`kernel/translation`](../../kernel/translation).

## Host checks

The [Rust workloads](src/mac_test.rs) replace `tests/cpu/{arithmetic,x86_float,complex_float}.c` from
[`91a5bd73`](https://github.com/nikhil-pandey/pectin/tree/91a5bd73/tests/cpu). Each starts its original random
sequence and compares the emulated registers and flags with instructions executed by the Mac.

- FlagM and rounding cover 1,050 encodings and 6,258,000 trials.
- Scalar floating point covers 36 encodings and 14,400,000 trials when the Mac reports FEAT_AFP. The allowed
  underflow flag difference is limited to results rounded to the smallest normal value.
- Complex and widening operations probe 248 encodings, including reserved forms. Each supported encoding gets
  1,000 trials in each of 32 FPCR modes.

On Apple Silicon, `bazelisk test //crates/kernel-el1:mac_test` runs these three cases serially. The
[instruction tables](../../tests/cpu/mac_instructions.S) provide the hardware results. The
[native probe](../../tests/cpu/complex_probe.c) handles SIGILL only at the instruction under test with its own
register snapshot. Both the trap and the jump target stay inside the native call. It restores the prior signal
disposition, mask and floating-point state before returning to Rust.

The [Rosetta hook workload](../rosetta-hook/src/probe.rs) calls the same Rust flag, instruction decoding and
register functions through the test-only `//crates/kernel-el1:for_tests` library. The
[fast path](../../tests/cpu/fast_path.c) and [emulation](../../tests/cpu/emulation.c) workloads still use the
C arithmetic headers as independent references.
