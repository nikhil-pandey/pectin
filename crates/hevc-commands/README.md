# HEVC host comparisons

This standalone archive supplies `hfe_sizes`, `hfe_check_fifo` and `hfe_registers` to the
[native comparisons](../../tests/hevc/BUILD.bazel). Run `bazelisk test //crates/hevc-commands:tests`.

The [driver](../driver-hevc/README.md) calls the safe [layout](../hevc-layout/README.md) and
[register](../hevc-registers/README.md) libraries directly. Keeping the C entry points in their own archive
lets Cargo build the host comparisons with either panic mode while the kernel driver owns its trap.
