# HEVC command validation and register writes

The [kernel driver](../driver-hevc/src/submission.rs) and [host comparisons](../hevc-commands/src/ffi.rs)
share this safe `no_std` library. The [FIFO validator](src/check.rs) checks the relocated commands against
the used bitstream window. The [register planner](src/regs.rs) checks all source and destination spans
before writing either phase. Separate FIFO and bitstream windows let simultaneous submissions borrow the
same [session map](../hevc-layout/src/lib.rs) without changing it.

`bazelisk test //crates/hevc-commands:tests` checks both libraries and compares the register lists and
FIFO decisions with the retained [driver](../../drivers/video/) and [media](../../media/hevc/lib/) code.
The [C layout checks](../../tests/hevc/commands_layout.c) correspond to [Rust assertions](src/abi.rs).
