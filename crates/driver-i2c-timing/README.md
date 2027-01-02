# Pectin DesignWare I²C timing

The [camera polling master](../driver-camera/src/i2c.rs) and the
[expansion header transfer](../driver-i2c/src/transaction.rs) share the [SCL calculation](src/lib.rs).
Each driver has its own native entry points and kernel panic handler. A separate safe `no_std` library
lets both drivers use the same arithmetic without embedding the other driver's native interface.

`compute` accepts the controller clock in Hz and selects 100 kHz standard mode or 400 kHz fast mode.
The camera programs both timing banks on initialization and recovery. The header programs the selected
bank for each transfer. Both keep their existing register order, timeout and interrupt behavior.

Run `bazelisk test //crates/driver-i2c-timing:tests` for both [camera](../../tests/drivers/cam_rp1_host_test.cpp)
implementations and the [Rust header workload](../driver-i2c/src/tests.rs). The camera fixture checks
the programmed counts, spike filter and SDA hold against the [C++ calculation](../../drivers/i2c/designware.hpp).
Live CAM0 probing and I²C1 transfers remain in the [final Pi pass](../../docs/rust-migration.md#final-pi-verification).
