# Pectin RP1 GPIO

The [request policy](src/requests.rs) checks each controller's operations, caller permissions and the fields of the
[public request](../../drivers/gpio/RP1IO.h). The [pin policy](src/pins.rs) selects claimable pins and derives the
mux and pad values. [Edge accounting](src/events.rs) runs under the native bank lock.

The [native driver](../../drivers/gpio/header.cpp) owns client identities, interrupts and register access.
[Bank and Claims](../../drivers/gpio/pins.hpp) save and restore each pin's state and use the RP1 set and clear aliases
to preserve unrelated outputs.

Run `bazelisk test //crates/driver-gpio:tests` for [request and permission checks](src/tests.rs) and the
[native register probe](../../tests/drivers/header_pins.cpp). Live GPIO17 checks remain in the
[final Pi pass](../../docs/rust-migration.md#phase-13-expansion-header).
