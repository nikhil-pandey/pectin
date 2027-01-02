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

The [session policy](src/session.rs) checks the five selector shapes using counts and presence flags.
The submit selector still allows a mapped descriptor. Its header is checked after the driver resolves
the source. A validated job leaves a 20-byte picture record in its reserved stream. The driver lends
that record and the session's zeroed 584-byte progress record to Rust under the same lock. No borrow
crosses a sleep, unlock or DMA operation.

A queued picture can refer to a waiting writer. Before starting the job, the worker checks actual
reference and motion availability again. A late failure changes accepted state only if that job is
still the newest writer. Completion and cancellation update the same 16-entry ring. Waiters recheck
the session after each wake and receive a copy of the last matching nonzero serial.

Run `bazelisk test //crates/driver-hevc:tests //crates/hevc-bitstream:tests //crates/hevc-layout:tests`
for the Rust checks and command workloads.
The [identity script](../../tests/drivers/run_hevc_identity_tests.sh) uses local firmware trees. Optimized macOS
checks build the driver with the same abort strategy as the layout library. Rust rejects linking that library
into an unwinding archive on both Apple targets.

The kernel build checks the reachable driver code for runtime dependencies and reserved register use. Live mappings,
decode, seek, failures and teardown remain in the [final Pi pass](../../docs/rust-retirement.md#hevc).
