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

## Freestanding CPU checks

The [CPU runner](../../tests/cpu/run.py) builds `//crates/kernel-el1:qemu_device_memory` for the
`aarch64-unknown-none-softfloat` target. This test archive compiles the EL1 entry logic with the
[device memory workload](src/qemu/device_memory.rs) and its own identity-mapped RAM. The production archive
continues to use XNU's physical address lookup. The [thread stubs](../../tests/cpu/thread_stubs.S) trap if
any EL1 workload unexpectedly requests processor binding.

The workload preserves [the original checks](https://github.com/nikhil-pandey/pectin/blob/3eb82d8a/tests/cpu/device_memory.c)
for the absent GICv2 banks, all four LDAPUR and STLUR widths, five device addresses, split accesses at the end of
RAM and instruction fetch from device memory. The [frame layout](src/qemu.rs) is checked independently of the
EL1 context. The test images keep their own bytewise memory routines so the compiler runtime cannot use x18.
