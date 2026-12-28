# Pectin serial driver

[Line settings and events](src/line.rs) translate IOSerialFamily values for the RP1 PL011.
The [queue logic](src/queue.rs) advances the 4,096-slot ring, handles XON/XOFF and decides when TX can run.

The [native port](../../drivers/serial/pl011.cpp) owns both queues. Under its simple lock it checks space or
available data, passes a copy of the cursor and sample to [Rust](src/ffi.rs), and applies the result before
the next FIFO access. Samples with error bits bypass software flow control. The queue preserves all 16 bits
until the native caller handles the event and pops the low byte. An overrun is reported before the data byte.

The [shared reset](../../drivers/serial/queue.hpp) writes only the two cursor fields. The first reset during
publication follows interrupt routing and runs outside the usual guard. It needs no prior cursor value or
borrow of the queue. Interrupt masking, register I/O, throttling and wakeups remain in the port.

Run `bazelisk test //crates/driver-serial:tests` for the [Rust queue cases](src/queue/tests.rs), both versions
of the [header workload](../../tests/drivers/header_test.cpp), Clippy and formatting. Check software flow
control and [interrupt-driven loopback](../../docs/rust-migration.md#phase-13-expansion-header) on the Pi.
