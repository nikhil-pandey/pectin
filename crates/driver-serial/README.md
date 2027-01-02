# Pectin serial driver

[Line settings and events](src/line.rs) translate IOSerialFamily values for the RP1 PL011.
The [queue logic](src/queue.rs) advances the 4,096-slot ring, handles XON/XOFF and decides when TX can run.
The [locked port](src/port.rs) programs the UART, interprets the
[shared stream protocol](../driver-serial-stream/README.md), watches state and handles blocking transfers.
Each call returns before a native sleep. A writer resumes at the first unaccepted byte. A reader stops at a
queued error even before its requested minimum. Only a client waiting for the transmit shifter to drain
receives a timeout based on the configured rate.

The [header controller](../../drivers/gpio/header.cpp) lends the clock and GPIO windows, the requested UART mask
and its interrupt state to the [serial service](src/service.rs). The shared startup archive supplies the same
checked IORS232SerialStreamSync slots as Bluetooth. PL011 requires a successful pre-load, constructs its class
and calls post-load even on construction failure. It ignores the post-load result as in
`drivers/serial/pl011.cpp` at `f5c9d2c5`. Each successfully attached and registered port sets its mask bit.

The [device](src/service/device.rs) owns two zeroed queues before interrupt routing. In `f5c9d2c5`, routing
precedes the first reset, which runs outside the simple lock. We have no guarantee that an IRQ cannot arrive
during that reset. The reset and the IRQ's activation check use relaxed atomic accesses to the same flag word,
so those accesses can overlap without a Rust data race. The device remains inactive until after attach. An
inactive IRQ never borrows either queue or the flow state. The reset clears only the cursors in each queue.
The first reset and IRQ may still both clear the device's interrupts, in the original register order.

Under the port's simple lock, the [FIFO service](src/pump.rs) accepts up to 64 samples, applies the receive
watermarks and sends up to 16 bytes before setting the next interrupt mask. Only an idle transmitter or
its own threshold interrupt permits a refill. Error samples retain all 16 bits and bypass XON/XOFF.
Overrun reaches the client before the data byte. Send and receive callers use the same queue operations
as the FIFO service.

The [IOSerialFamily callbacks](src/service/callbacks.rs) mask interrupts before taking the simple lock and restore
the prior mask after unlocking. Waiters enroll while locked, drop all port borrows before unlocking and reacquire
the lock even after interruption. The IRQ takes the same lock without changing interrupt state. It clears pending
bits, services an active port, acknowledges RP1 and wakes waiters before unlocking. Register accesses use the
[shared MMIO barriers](../kernel-iokit/src/mmio.rs).

Run `bazelisk test //crates/driver-serial:tests` for the [queue cases](src/queue/tests.rs),
[activation and transfers](src/tests.rs), Clippy and formatting. Check software flow
control and [interrupt-driven loopback](../../docs/rust-migration.md#phase-13-expansion-header) on the Pi.
