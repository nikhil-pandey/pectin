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
[Rust probe](src/mac_test/probe.rs) replaces
[`complex_probe.c` at f49c352f](https://github.com/nikhil-pandey/pectin/blob/f49c352f/tests/cpu/complex_probe.c).
Only a hardware SIGILL at the active instruction with the probing thread's snapshot address in X10 is recoverable.
The handler advances the saved PC to the entry's `RET`. Darwin restores the signal mask on normal signal return,
and the assembly runner completes its register cleanup. The probe restores the prior SIGILL disposition, FPCR
and FPSR on both paths. The saved PC and X10 offsets follow the arm64 Darwin SDK's `sys/ucontext.h` and
`mach/arm/_structs.h`.

The [Rosetta hook workload](../rosetta-hook/src/probe.rs) calls the same Rust flag, instruction decoding and
register functions through the test-only `//crates/kernel-el1:for_tests` library.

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

The [fast-path workload](src/qemu/fast_path.rs) in `//crates/kernel-el1:qemu_fast_path` runs each word at EL0
and checks the return PC, NZCV, FPSR, FPCR, every general and vector register and the number of exceptions
passed on to XNU. Its [reference model](src/qemu/fast_path/reference.rs) ports the FlagM, rounding and scalar
floating-point predictors from the
[original headers](https://github.com/nikhil-pandey/pectin/tree/533d37be/kernel/translation). It shares only the
native scalar FPU runner with EL1. The [execution harness](src/qemu/fast_path/native.rs) preserves the
[original workload](https://github.com/nikhil-pandey/pectin/blob/533d37be/tests/cpu/fast_path.c)'s translated
thread, FP access, kept-site and direct-map transitions.

The [four-CPU workload](src/qemu/emulation.rs) in `//crates/kernel-el1:qemu_emulation` replaces
[`emulation.c` at e89d05e4](https://github.com/nikhil-pandey/pectin/blob/e89d05e4/tests/cpu/emulation.c).
Its [138 instruction forms](src/qemu/emulation/forms.rs) compare aligned and unaligned accesses, then check
missing, read-only, copy-on-write and uncached pages, including changes immediately before a swap.
[Three secondary CPUs](src/qemu/emulation/workers.rs) race their loads, stores and additions against changes
to the same mapping. The [complex instruction reference](src/qemu/emulation/complex.rs) predicts each of five
forms independently for 2,000 runs, including single steps and noncontiguous code pages.

The [exception vector](../../tests/cpu/emulation_entry.S) restores the caller's stack only after Rust returns
from the last exception. The assembly swap wrapper keeps PAN set for the page-table update, restores its prior
value and branches to the original `user_swap`. The recovery path retains the assembly frame it expects.
The [mock XNU callbacks](src/qemu/emulation/native.rs) are ordinary Rust functions. The production archive
continues to import XNU's native callbacks. This workload and its reference calculations retain
[Cam396's Project Malum credit](../../ACKNOWLEDGMENTS.md) and [license](../../third_party/licenses/cam396.txt).
