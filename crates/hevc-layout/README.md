# HEVC buffer layout

The [layout calculation](src/lib.rs) supplies the same SAND column sizes and scratch allocations to the
[driver](../driver-hevc/src/submission.rs) and [VideoToolbox engine](../hevc-videotoolbox/src/engine_kernel.rs).
The driver's [address planner](../driver-hevc/src/address.rs) and [register planner](../hevc-registers/src/regs.rs)
also share the DMA window records. The library is safe `no_std` Rust. Each final archive supplies its own panic runtime.

Run `bazel test //crates/hevc-layout:tests //crates/hevc-commands:tests` to exercise stripe boundaries and
row rounding, then compare the [host adapter](../hevc-commands/src/ffi.rs) with both C layouts. The
[driver tests](../../tests/hevc/layout.c)
also check nullable outputs. Hardware validation follows the [HEVC retirement plan](../../docs/rust-retirement.md#hevc).
