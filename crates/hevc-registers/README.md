# HEVC command validation and register writes

The [kernel driver](../driver-hevc/src/submission.rs) and [command workload](../hevc-bitstream/src/commands.rs)
share this safe `no_std` library. The [FIFO validator](src/check.rs) checks the relocated commands against
the used bitstream window. The [register planner](src/regs.rs) checks all source and destination spans
before writing either phase. Separate FIFO and bitstream windows let simultaneous submissions borrow the
same [session map](../hevc-layout/src/lib.rs) without changing it.

`bazelisk test //crates/hevc-decoder:tests //crates/hevc-layout:tests` checks both libraries. The decoder
comparison compiles the [native layout checks](../../tests/hevc/commands_layout.c) corresponding to the
[Rust assertions](src/abi.rs). The original register planners in `drivers/video/hevc_regs.c` and
`media/hevc/lib/emit.c`, and the FIFO checks in `drivers/video/hevc_check.c` and `media/hevc/lib/check.c`,
are available at `3ed2fff8`. The remaining [native emitter](../../media/hevc/lib/emit.c) serves the decoder
and CABAC comparisons.
