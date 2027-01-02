# Pectin RP1 GPIO

The [request policy](src/requests.rs) checks each controller's operations, caller permissions and the fields of the
[public request](../../drivers/gpio/RP1IO.h). The [pin code](src/pins.rs) checks availability, records ownership and
saves a fresh register sample before changing the mux. It gates the pad during changes and restores the saved state
on release. RIO set and clear aliases preserve unrelated pins.

The [early console probe](src/console.rs) reads the Apple tree's UART range. It accepts only the debug or header
UART with the expected register span and enabled transmitter. Startup publishes the mapping once with the physical
address. Acquire and release ordering keeps concurrent diagnostics from observing a partial mapping. As in
[the native entry](../../platform/bcm2712/uart_log.hpp), each caller [formats the line](src/console/format.rs)
before trying the shared lock. Contention drops that line and a full FIFO can time out during any byte.

[Setup](src/setup.rs) checks the retained boot plan, maps Bank 0, reserves pins already in use and configures the
requested buses. It lends the serial driver its pin and interrupt resources before [publishing services](src/publication.rs).
Each controller uses a separate class and its own properties. Only firmware declarations produce child services.
The driver sends no bus probes. A service can open while startup publishes another one, so the provider slots use
atomic pointers. The controller retains its allocation even after a partial setup failure, as at `7c25e93f`.

The [IOUserClient callbacks](src/client.rs) check the full request and reply sizes, allowed operations and caller
privilege before copying input. The service lock serializes ownership and close. The [interrupt handler](src/edges.rs)
holds the edge lock for [sampling, clearing and counting](src/events.rs). A waiter takes the service lock first,
then the edge lock. It enrolls before releasing either lock and rechecks ownership after every wake. GPIO access
uses the shared [volatile MMIO operations and ARM barriers](../kernel-iokit/src/mmio.rs).

The [I²C and SPI bus interfaces](src/bus.rs) borrow the mapped DesignWare registers. SPI drives its active-low
chip select through the RIO set and clear aliases. Each routed bus uses its own pending flag as the XNU wait
channel. The IRQ receives that bus as its context. A waiter holds the shared edge lock across mask installation,
the raw-status check and enrollment, then releases it before blocking. An unrouted bus keeps polling under
the same transfer deadline.

[Header interrupts](src/interrupts.rs) share the startup archive's RP1 routing state. The startup thread registers
the handler and enables the IOService vector before routing the level interrupt. A failed route disables the vector
and unregisters the handler. Only successful routes update the enabled mask. Each IRQ handler acknowledges its own
source through the same vector map without taking the RP1 configuration lock.

Run `bazelisk test //crates/driver-gpio:tests` for [request, permission and register cases](src/tests.rs).
The register model and pin operations come from `tests/drivers/header_pins.cpp` and `drivers/gpio/pins.hpp`
at `8e46d352`. Live GPIO17 checks remain in the [final Pi pass](../../docs/rust-migration.md#phase-13-expansion-header).
