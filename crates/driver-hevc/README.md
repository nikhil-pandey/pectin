# Pectin HEVC driver

The [native service](../../drivers/video/hevc_service.cpp) owns the session, descriptors, lock and hardware
publication. At open, [admission](src/submission.rs) checks the counts and calculates
[buffer sizes](../hevc-layout/src/lib.rs).
The [address planner](src/address.rs) measures the mapping and then walks it again to populate the tables.
A 48-byte cursor keeps the order, guard gaps, padding, plane offsets and table count consistent across passes.
Native code reads physical segments and writes the tables. A failed mapping stops further descriptor access.

Before accepting a job, the service reserves the stream and copies the caller's FIFO once. Rust relocates
that private copy, checks the [commands](../hevc-registers/src/check.rs) and plans
[both register lists](../hevc-registers/src/regs.rs). Each job borrows the immutable session map and supplies
its own two input windows. The service rechecks session and reference state under its lock before queueing.

Run `bazelisk test //crates/driver-hevc:tests //crates/hevc-commands:tests` for the Rust checks and host comparisons.
The [identity script](../../tests/drivers/run_hevc_identity_tests.sh) uses local firmware trees. Optimized macOS
checks build the driver with the same abort strategy as the layout library. Rust rejects linking that library
into an unwinding archive on both Apple targets.

The kernel build checks the reachable driver code for runtime dependencies and reserved register use. Live mappings,
decode, seek, failures and teardown remain in the [final Pi pass](../../docs/rust-retirement.md#hevc).
