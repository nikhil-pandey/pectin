# Pectin RP1 GPIO

The [request policy](src/requests.rs) checks each controller's operations, caller permissions and the fields of the
[public request](../../drivers/gpio/RP1IO.h). The [pin code](src/pins.rs) checks availability, records ownership and
saves a fresh register sample before changing the mux. It gates the pad during changes and restores the saved state
on release. RIO set and clear aliases preserve unrelated pins.

The [native driver](../../drivers/gpio/header.cpp) owns client lifetimes, locks and mappings. It lends the claim table
under the service lock. The [interrupt handler](../../drivers/gpio/edges.hpp) lends one event record under the edge
lock for [sampling, clearing and counting](src/events.rs). The [register callbacks](../../drivers/gpio/controller.hpp)
use the mapped Bank 0 windows and the volatile accessors and barriers in
[MmioRegion](../../kernel/runtime/vma2_kpi.hpp). Single reads, writes and SPI chip selects stay in the native driver.

[Header interrupts](src/interrupts.rs) share the startup archive's RP1 routing state. The startup thread registers
the handler and enables the IOService vector before routing the level interrupt. A failed route disables the vector
and unregisters the handler. Only successful routes update the enabled mask. Each IRQ handler acknowledges its own
source through the same vector map without taking the RP1 configuration lock.

Run `bazelisk test //crates/driver-gpio:tests` for [request, permission and register cases](src/tests.rs).
The register model and pin operations come from `tests/drivers/header_pins.cpp` and `drivers/gpio/pins.hpp`
at `8e46d352`. Live GPIO17 checks remain in the [final Pi pass](../../docs/rust-migration.md#phase-13-expansion-header).
