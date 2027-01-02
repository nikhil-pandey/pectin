# Pectin expansion header SPI

The [DesignWare SSI exchange](src/ssi.rs) checks the requested rate against the firmware limit, programs an even
divisor and verifies the frame width before asserting chip select. The [native adapter](native/ssi.hpp) borrows the
locked controller and disjoint buffers for the duration of the call. The [header driver](../../drivers/gpio/header.cpp)
controls the GPIO chip select and supplies the register, clock and interrupt wait callbacks.

Run `bazelisk test //crates/driver-spi:tests` for the [register and FIFO model](src/tests.rs). It checks all four
modes with both frame width layouts, a stalled FIFO and overflow. Live SPI0 checks remain in the
[final Pi pass](../../docs/rust-migration.md#phase-13-expansion-header).
