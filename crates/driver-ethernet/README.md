# RP1 Ethernet

The [early en0 service](src/registry.rs) follows `drivers/ethernet/registry.cpp` at `f64185cc`.
IOTimeSyncClockManager needs the hardware address before the rest of the board is ready. The driver
registers the controller first, then publishes its interface using IOService initialization. The
interface borrows IOService methods for every overlapping slot because its networking-family private
fields are unset. XNU calls the [MAC driver's](../../drivers/ethernet/eth_rp1_macb.cpp) shutdown and
`ifnet` methods directly. The shared power-plane join still runs between controller start and registration.
After both services register, a MAC update attempts both properties even if the first write fails.

Each [Clause 22 transaction](src/gem.rs) takes the native MDIO lock once, polls the GEM idle bit,
writes the maintenance command and polls again before reading a result. Each wait allows 10,000
attempts with a two-microsecond delay after every busy sample. Either timeout releases the lock and
returns the driver's original failure value. The [adapter](src/ffi/phy.rs) borrows the register,
timer and lock operations only for the synchronous request.

After the native reset pulse, Rust probes PHY addresses 1 and 0 in that order. It preserves the
BCM54213PE RGMII delays, EEE advertisement settings, restart sequence and diagnostic readbacks from
[the original driver at `b7a753e`](../../drivers/ethernet/eth_rp1_macb.cpp). Startup takes its extra
autonegotiation sample even when discovery failed. The worker polls the latch-low link bit twice,
updates the MAC and interface on mode changes, and posts an event only when the carrier changes.
Pre-reset ID reads use the native transaction entry point. Probe, setup, link polling and the
[MDIO fixture](src/gem/tests.rs) call the same Rust operation directly. The fixture checks the
maintenance command, both timeout paths, negotiated modes and MAC configuration.

The [queue startup](src/ring/queues.rs) requests all four DMA pages before attempting any mappings.
The native driver owns the IOKit descriptors and keeps the linear transmit buffer cached. Rust parks
unused queues and initializes the transmit ring, then requests and arms each receive mbuf in turn.
After the ring setup succeeds, Rust programs the AXI pipeline and DMA controls before the primary
queue addresses and the enabled secondary queues. [Native operations](src/ffi/queues.rs) keep the
register writes, barriers and object lifetimes in the driver.

Under the driver's transmit lock, the [ring policy](src/ring.rs) walks the mbuf chain, skipping empty
segments. The native driver maps each segment and cleans its cache lines. A mapping failure or a 25th
nonempty segment selects the shared linear buffer. The driver holds the packet for retry if that buffer
is busy or the ring has too few slots. A completely empty chain is dropped.

Rust publishes an admitted packet in reverse descriptor order. The
[descriptor adapter](src/ffi/descriptor.rs) accesses each live slot through a raw pointer into the
driver's mapped DMA page. It writes the address and reserved words with separate volatile 32-bit stores.
The driver supplies a store barrier before the head status transfers ownership to GEM,
then a second barrier before committing the packet record and advancing the head. Rust checks whether
GEM is still sending and records a pending kick if necessary. Both initial submission and recovery
set TSTART through the same read-modify-write operation. The driver counts the sent packet afterward.

Before reclamation on submission, Rust acknowledges the low status byte only if nonzero. The interrupt
worker skips this step. Both paths issue a load barrier before reading the ring and a store barrier
only when progress was made. Completion uses the head's ownership bit and the software descriptor count. The
[consumer](src/ffi/transmit.rs) detaches the head record before releasing the shared copy buffer. Rust
restores each idle status and advances the tail around the ring before the native driver frees the packet.
The [controller](../../drivers/ethernet/eth_rp1_macb.cpp) supplies both barrier instructions.
After releasing the Rust borrows of the tail and busy flag, Rust restarts a stalled
interface on progress, then checks for a missed transmit start. It clears the pending flag only when
GEM has stopped and compares the device's next descriptor against the producer head before retrying.

The [receive loop](src/ffi/receive.rs) borrows the cursor under the receive lock. Both the worker and
XNU input polling consume the same Rust batch logic. Each acquired descriptor uses a fresh mbuf or
recycles the original. Rust clears status, writes the high word and clears the reserved word before
the first store barrier, then gives GEM ownership with the low word and fences again. Only then does the adapter pass
the old packet to the input chain. The worker counts consumed descriptors, including malformed and
dropped frames. XNU polling returns only delivered packets and their full frame lengths.

The interrupt worker probes the receive and transmit cursors under their respective locks. It releases
each lock before taking the next, with interrupts restored before either probe. It still checks the
pending interrupt under the IRQ lock before sleeping.

Run `bazelisk test //crates/driver-ethernet:unit` for the MDIO checks, [fragment mapping](src/tests.rs)
and [queue and receive cases](src/ring/tests.rs). These cover every head and tail combination, all queue
enable masks, page allocation failures, receive budgets and the shared transmit buffer decision.

The [descriptor cases](src/ffi/descriptor/tests.rs) check the same volatile stores on either side of
the ownership fences, ring wrap and packet release. They replace `tests/drivers/ethernet_descriptors_test.cpp`
and the descriptor helpers in `native/ethernet_policy.hpp` at `181c0545`.
The [interface cases](src/ffi/ioctl/tests.rs) use the production packed reads and writes for media and MTU
requests. On macOS the [SDK check](src/ffi/ioctl/sdk.rs) also verifies the independent constants, offsets and
sizes against the target headers as a build dependency. Run the [full suite](../../tests/drivers/run_ethernet_tests.sh)
on macOS. Link negotiation and packet traffic remain in the final Pi pass.
