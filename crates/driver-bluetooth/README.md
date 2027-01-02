# CYW43455 Bluetooth

The [native bring-up thread](../../drivers/bluetooth/bluetooth_cyw43455.cpp) lends the HCD property to Rust
and releases it before mapping. The [handoff check](src/hcd.rs) accepts only the fixed boot reservation.
Rust calculates its [page coverage](../kernel-io-pages/src/lib.rs) and verifies the exact image length with
the shared radio CRC reader. Native code maps the pages and performs aligned device reads.
The thread then configures the pins and power cycles the controller. It can make two attempts before registering
the serial port.
During each attempt, [Rust](src/boot.rs) runs the synchronous H4 exchange before the UART interrupt is enabled.

Rust starts at 115,200 baud, tries the 3 Mbps ROM download rate and enters the minidriver. It checks each record
before requesting its payload through the [shared radio reader](../platform-firmware/src/radio.rs). Each read uses
an aligned 32-bit device access, including the final partial word. After launch, Rust returns to 115,200 baud
and reads the running firmware version.

The driver then asks the board mailbox for the address and falls back to Ethernet if necessary. This happens
between the two [Rust calls](src/ffi/boot.rs) because the mailbox uses its own Rust transport. Rust applies the
original address adjustment when lookup succeeded, programs the address in little-endian order and verifies
the operational 3 Mbps link. Native callbacks provide register access, uptime, short delays, sleeps and logging.

The receive loop drains each event and keeps the prefix that fits the caller's 16 or 32 scratch bytes. This avoids
a freestanding copy that used XNU's reserved x18 register. Every caller can inspect the four-byte completion header.
The version request consumes twelve bytes only after a successful reply of at least that length.

The [serial worker](src/port.rs) runs one nonblocking batch under the native port lock. It reads up to 64 bytes
and writes up to 64 bytes, calling the [H4 parsers](src/h4.rs) directly. It reserves 260 free receive bytes for a
complete event and decides delivery when each packet starts. On a transmit flush or release it keeps the suffix
of a packet that has already started on the wire. BlueTool probes share the same queues and wakeups.

The [locked port](src/ffi/port.rs) borrows individual state fields and the 16 KiB receive and 8 KiB transmit
[rings](src/ring.rs). The native allocations start uninitialized, so only counted slots can be read. Native
callbacks access UART registers, uptime, wait channels and separate diagnostic counters. All borrows end before
sleep, unlocking or registry publication.

The [session](src/session.rs) applies the [IOSerialFamily protocol](../driver-serial-stream/README.md) to each
open, release, event and masked state change. It keeps the requested line settings for queries while UARTA runs
at 3 Mbps. A waiting caller retries with a fresh locked view after XNU wakes it. The worker computes the UART
interrupt and ready masks together. Native code rechecks the status under the interrupt lock before waiting up
to five seconds. Without an interrupt, the worker polls every millisecond for the first 50 ms of inactivity
and every four milliseconds afterward. The BlueTool flag and byte totals remain in native storage because
the driver logs them after unlocking.

Run `bazelisk test //crates/driver-bluetooth:unit` for the [HCD descriptor](src/hcd/tests.rs) and
[H4 framing cases](src/tests.rs). The latter pass packet fragments through the locked Rust port and check
payload boundaries, chip queries, cancel replies and connection completions against recorded wire bytes.

On AArch64, `//tests/drivers:bluetooth_port` compiles the [actual driver](../../drivers/bluetooth/bluetooth_cyw43455.cpp)
with a [model UART and kernel](../../tests/drivers/bluetooth_port_test.cpp). It exercises IOSerialFamily callbacks,
locking, worker wakeups, interrupted sessions and BlueTool. The driver includes an ARM64 hypervisor call even
with the mock kernel. The [SDIO fixture](../../tests/wifi/test_wifi_sdio.cpp) checks the shared word reader and
Bluetooth descriptor. Cold startup and pairing with Wi-Fi active remain part of final Pi verification.
