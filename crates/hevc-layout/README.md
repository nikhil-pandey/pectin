# HEVC buffer layout

The [layout calculation](src/lib.rs) supplies the same SAND column sizes and scratch allocations to the
[kernel command adapter](../hevc-commands/src/ffi.rs) and [VideoToolbox engine](../hevc-videotoolbox/src/engine_kernel.rs).
The library is safe `no_std` Rust. Each final archive supplies its own panic runtime.

Run `bazel test //crates/hevc-layout:tests //crates/hevc-commands:tests` to exercise stripe boundaries and
row rounding, then compare the native entry point with both C layouts. The [driver tests](../../tests/hevc/layout.c)
also check nullable outputs. Hardware validation follows the [HEVC retirement plan](../../docs/rust-retirement.md#hevc).
