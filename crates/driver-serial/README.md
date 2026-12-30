# Pectin serial driver

[Line settings and events](src/line.rs) translate IOSerialFamily values for the RP1 PL011.
The [queue logic](src/queue.rs) advances the 4,096-slot ring, handles XON/XOFF and decides when TX can run.

The [native port](../../drivers/serial/pl011.cpp) owns and zeroes both 4,096-slot queues before routing interrupts.
Its first reset follows routing and runs outside the usual guard. [Reset](../../drivers/serial/queue.hpp) writes
only the two cursor fields. The port checks activation before lending the queues, so an interrupt during
publication never borrows either queue in Rust.

Under the port's simple lock, the [FIFO service](src/pump.rs) accepts up to 64 samples, applies the receive
watermarks and sends up to 16 bytes before setting the next interrupt mask. Only an idle transmitter or
its own threshold interrupt permits a refill. Error samples retain all 16 bits and bypass XON/XOFF.
Overrun reaches the client before the data byte. Send and receive callers use the same queue operations
as the FIFO service.

The [adapter](native/line.hpp) lends [Rust](src/ffi.rs) a flow snapshot and two disjoint queues. The register
callbacks access only the mapped UART and preserve its native memory barriers. The port restores the flow state
before acknowledging the board interrupt or waking clients. Native code retains the lock, waits and wakeups.

Run `bazelisk test //crates/driver-serial:tests` for the [Rust queue cases](src/queue/tests.rs), both versions
of the [header workload](../../tests/drivers/header_test.cpp), Clippy and formatting. Check software flow
control and [interrupt-driven loopback](../../docs/rust-migration.md#phase-13-expansion-header) on the Pi.
