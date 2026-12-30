# RP1 Ethernet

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
The pre-reset ID reads and host MDIO fixture use the single transaction entry point. Probe, setup
and link polling call that same Rust operation directly. The [negotiated mode assertions](src/gem/tests.rs)
check the original auxiliary status values without a separate driver export.

The [queue startup](src/ring/queues.rs) requests all four DMA pages before attempting any mappings.
The native driver owns the IOKit descriptors and keeps the linear transmit buffer cached. Rust parks
unused queues and initializes the transmit ring, then requests and arms each receive mbuf in turn.
After the ring setup succeeds, Rust programs the AXI pipeline and DMA controls before the primary
queue addresses and the enabled secondary queues. [Native operations](src/ffi/queues.rs) keep the
volatile writes, barriers and object lifetimes in the driver.

Under the driver's transmit lock, the [ring policy](src/ring.rs) walks the mbuf chain, skipping empty
segments. The native driver maps each segment and cleans its cache lines. A mapping failure or a 25th
nonempty segment selects the shared linear buffer. The driver holds the packet for retry if that buffer
is busy or the ring has too few slots. A completely empty chain is dropped.

Rust publishes an admitted packet in reverse descriptor order. The
[native adapter](native/ethernet_policy.hpp) writes each DMA address and the reserved
word using volatile stores. It issues a store barrier before the head status transfers ownership to GEM,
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
recycles the original. Native code publishes the high word and clears status before the first store
barrier, then gives GEM ownership with the low word and fences again. Only then does the adapter pass
the old packet to the input chain. The worker counts consumed descriptors, including malformed and
dropped frames. XNU polling returns only delivered packets and their full frame lengths.

The interrupt worker probes the receive and transmit cursors under their respective locks. It releases
each lock before taking the next, with interrupts restored before either probe. It still checks the
pending interrupt under the IRQ lock before sleeping.

The [host workload](../../tests/drivers/ethernet_host_test.cpp) builds against the original C++ templates
and the Rust-backed adapters. Its mapping and descriptor checks use the same submission entry point
as the kernel. The receive fixture uses the production drain path. The
[standalone assertions](src/ring/tests.rs) check every head and tail combination, receive status bits
and checksum flags directly in Rust. The interface workload also needs the Darwin SDK.
