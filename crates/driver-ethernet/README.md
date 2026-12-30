# RP1 Ethernet

The [ring policy](src/ring.rs) publishes a transmit packet in reverse descriptor order under the driver's
transmit lock. The [native adapter](native/ethernet_policy.hpp) writes each DMA address and the reserved
word using volatile stores. It issues a store barrier before the head status transfers ownership to GEM,
then a second barrier before the driver updates its metadata and starts the transmitter.

Completion uses the head's ownership bit from the device and the descriptor count from software. The
[consumer](src/ffi/transmit.rs) detaches the head record before releasing the shared copy buffer. Rust
restores each idle status and advances the tail around the ring before the native driver frees the packet.
The [controller](../../drivers/ethernet/eth_rp1_macb.cpp) retains the load and store barriers around
reclamation and the existing interface wake and transmitter restart order.

The [host workload](../../tests/drivers/ethernet_host_test.cpp) builds against the original C++ templates
and the Rust-backed adapters. The interface workload also needs the Darwin SDK.
