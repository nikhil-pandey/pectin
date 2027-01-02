# Pectin expansion header I²C

The [DesignWare transfer](src/transaction.rs) programs the selected [SCL timing](../driver-i2c-timing/README.md),
issues a repeated start for a combined transfer and keeps at most one read outstanding. A seven-bit address NACK
returns a distinct status. A stalled transfer aborts before the controller is disabled.

The [header driver](../driver-gpio/src/bus.rs) lends the locked controller and separate request and reply buffers
for one synchronous operation. It supplies register access, the microsecond clock and interrupt waits directly
through the Rust bus trait.

Run `bazelisk test //crates/driver-i2c:tests` for the [wire model](src/tests.rs), including command words, read-only
and write-only transfers, address NACK, timeout and interrupt wakeup. Live I²C1 checks remain in the
[final Pi pass](../../docs/rust-migration.md#phase-13-expansion-header).
