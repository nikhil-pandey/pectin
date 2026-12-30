# Pectin serial driver

[Line settings and events](src/line.rs) translate IOSerialFamily values for the RP1 PL011.
The [queue logic](src/queue.rs) advances the 4,096-slot ring, handles XON/XOFF and decides when TX can run.
The [locked port](src/port.rs) programs the UART, interprets the
[shared stream protocol](../driver-serial-stream/README.md), watches state and handles blocking transfers.
Each call returns before a native sleep. A writer resumes at the first unaccepted byte. A reader stops at a
queued error even before its requested minimum. Only a client waiting for the transmit shifter to drain
receives a timeout based on the configured rate.

The [native port](../../drivers/serial/pl011.cpp) owns and zeroes both 4,096-slot queues before routing interrupts.
Its first reset follows routing and runs outside the usual guard. That reset stays native and changes only the
two cursor fields in each queue. An interrupt checks activation before lending either queue to Rust.
The original [queue](../../drivers/serial/queue.hpp), [line](../../drivers/serial/line.hpp) and port operations
from `a99b21e` remain available under `PECTIN_CPP_REFERENCE`.

Under the port's simple lock, the [FIFO service](src/pump.rs) accepts up to 64 samples, applies the receive
watermarks and sends up to 16 bytes before setting the next interrupt mask. Only an idle transmitter or
its own threshold interrupt permits a refill. Error samples retain all 16 bits and bypass XON/XOFF.
Overrun reaches the client before the data byte. Send and receive callers use the same queue operations
as the FIFO service.

The [adapter](native/line.hpp) lends [Rust](src/ffi.rs) the line, flow state, flags and two disjoint queues.
The register callbacks access only the mapped UART and preserve its native memory barriers.
Native code retains the lock, interrupt acknowledgement, waits and wakeups.

Run `bazelisk test //crates/driver-serial:tests` for the [Rust queue cases](src/queue/tests.rs), both versions
of the [header workload](../../tests/drivers/header_test.cpp), Clippy and formatting. Check software flow
control and [interrupt-driven loopback](../../docs/rust-migration.md#phase-13-expansion-header) on the Pi.
