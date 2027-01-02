# HEVC buffer layout

The [layout calculation](src/lib.rs) supplies the same SAND column sizes and scratch allocations to the
[driver](../driver-hevc/src/submission.rs) and [VideoToolbox engine](../hevc-videotoolbox/src/engine_kernel.rs).
The driver's [address planner](../driver-hevc/src/address.rs) and [register planner](../hevc-registers/src/regs.rs)
also share the DMA window records. The library is safe `no_std` Rust. Each final archive supplies its own panic runtime.

Run `bazel test //crates/hevc-layout:tests //crates/hevc-commands:tests` to exercise stripe boundaries and
row rounding. The [direct layout workload](src/tests.rs) checks geometry and allocation limits. The
[command workload](../hevc-commands/src/ffi/tests.rs) verifies all eleven result words, missing output and
unchanged storage after rejection. The [native command comparison](../../tests/hevc/commands_parity.c)
still calls `hfe_sizes`. See `drivers/video/hevc_layout.c` at `8b9bac3b` for the original implementation.
Hardware validation follows the [HEVC retirement plan](../../docs/rust-retirement.md#hevc).
