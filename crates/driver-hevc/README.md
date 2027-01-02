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

The [ARM64 bus](src/bus.rs) keeps one 16 KiB mapping at `0x1000004000` for the entire boot.
The native engine supplies the kernel mapper and clock. Register accesses use 32-bit volatile
loads and stores with the barriers from `drivers/video/hevc_bus.cpp` at `260ac618`. Only MMU2
configuration registers and the shared IOMMUC control accept writes. The engine samples only
the control register on each of IOMMU4 and IOMMU5. A flush samples time before each read and
applies the 50 microsecond deadline only while the unit is busy.

The engine cleans CPU data before handing it to the decoder. After device writes complete,
Rust invalidates the exclusive whole pages in 64-byte lines between two system barriers.
Cleaning stale CPU data during this step could overwrite the decoder's output.

The [interrupt code](src/interrupt.rs) checks the startup mask and arms, acknowledges and completes each decoder
phase. It uses the register sequence from `drivers/video/hevc_engine.cpp` and `hevc_irq_bus.cpp` at `a53dcd85`.
The [native engine](../../drivers/video/hevc_engine.cpp) retains the controller mapping, ordered APB access, EL2
relay, lock and kernel wait event. Rust borrows the interrupt state only while that lock is held. A missing
interrupt masks the line and stops the decoder until reboot. A late wake with a valid completion can proceed.

Run `bazelisk test //crates/driver-hevc:tests //crates/hevc-bitstream:tests //crates/hevc-layout:tests`
for the Rust checks and command workloads.
The [identity script](../../tests/drivers/run_hevc_identity_tests.sh) supplies local firmware and its mutations
to the [board fixture](src/identity/tests.rs) outside Bazel. It checks each BCM2712 board and rejects another
chip, a missing board identifier, a disabled decoder and a different interrupt. These observations alone never
authorize register access or DMA.

Optimized macOS builds use the same abort strategy for the driver and the layout library. The Rust test
harness uses the unwinding variants of both the layout and register libraries.

The kernel build checks the reachable driver code for runtime dependencies and reserved register use. Live mappings,
decode, seek, failures and teardown remain in the [final Pi pass](../../docs/rust-retirement.md#hevc).
