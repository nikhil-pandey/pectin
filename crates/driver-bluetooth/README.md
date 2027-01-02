# CYW43455 Bluetooth

The [startup path](../kernel-runtime/src/discovery.rs) probes Wi-Fi before enabling Bluetooth. It supplies
the [Rust service](src/ffi/register.rs) with the release's serial method slots, mailbox channel and native
Ethernet address getter. The channel supplies the cached board revision. Class registration runs synchronously under
the host module's load scope. The 1,048-byte service, serial vtable and rings live for the boot. A separate
thread runs the [Rust firmware loader](src/ffi/boot.rs) before enabling UART interrupts. It checks the retained
[HCD property](src/hcd.rs), releases it and maps only the fixed Stage 1 reservation with the
[IOKit page mapper](../kernel-iokit/src/mmio.rs). The shared radio CRC reader verifies exactly 63,806 bytes.
The loader selects the C0 or D0 pin layout once and power cycles GPIO 29 before each of up to two attempts.

Rust starts at 115,200 baud, tries the 3 Mbps ROM download rate and enters the minidriver. It checks each record
before requesting its payload through the [shared radio reader](../platform-firmware/src/radio.rs). Each read uses
an aligned 32-bit device access, including the final partial word. After launch, Rust returns to 115,200 baud
and reads the running firmware version.

Rust samples the six [telemetry properties](../platform-mailbox-channel/src/lib.rs) before selecting
the pin layout from the cached revision. After upload, the [MAC query](../platform-mailbox-channel/src/property.rs)
checks the response and retains the returned bytes even for an all-zero address. The driver still tries
Ethernet when the mailbox does not supply a usable address. It adjusts the last byte on success, programs
the address in little-endian order and verifies the operational 3 Mbps link. UARTA uses the
[ARM timer delay](../kernel-iokit/src/timer.rs) shared with the fan. XNU provides uptime, sleeps and logging.

The UARTA handler masks the interrupt and wakes the worker under the IRQ lock. A failed enable or relay
unregisters the handler. The driver starts the worker before publishing BLTH to IOSerialBSDClient.

The receive loop drains each event and keeps the prefix that fits the caller's 16 or 32 scratch bytes. This avoids
a freestanding copy that used XNU's reserved x18 register. Every caller can inspect the four-byte completion header.
The version request consumes twelve bytes only after a successful reply of at least that length.

The [serial worker](src/port.rs) runs one nonblocking batch under the native port lock. It reads up to 64 bytes
and writes up to 64 bytes, calling the [H4 parsers](src/h4.rs) directly. It reserves 260 free receive bytes for a
complete event and decides delivery when each packet starts. On a transmit flush or release it keeps the suffix
of a packet that has already started on the wire. BlueTool probes share the same queues and wakeups.

The [serial methods](src/ffi/port.rs) use the [UARTA service](src/ffi/uart.rs) to borrow individual state
fields and the 16 KiB receive and 8 KiB transmit [rings](src/ring.rs). Only counted slots can be read.
The worker drops its field borrows before sleep, unlocking or registry publication.

The [session](src/session.rs) applies the [IOSerialFamily protocol](../driver-serial-stream/README.md) to each
open, release, event and masked state change. It keeps the requested line settings for queries while UARTA runs
at 3 Mbps. A waiting caller retries with a fresh locked view after XNU wakes it. The [worker](src/worker.rs)
computes the UART interrupt and ready masks together and rechecks the status under the interrupt lock before
waiting up to five seconds. Without an interrupt, the worker polls every millisecond for the first 50 ms of
inactivity and every four milliseconds afterward. The BlueTool flag and byte totals use atomic accesses for
logging after unlocking.

Run `bazelisk test //crates/driver-bluetooth:unit` for the [HCD descriptor](src/hcd/tests.rs) and
[H4 framing cases](src/tests.rs). The latter pass packet fragments through the locked Rust port and check
payload boundaries, chip queries, cancel replies and connection completions against recorded wire bytes.

The [UART model](src/tests/worker.rs) exercises the same worker, locking, wakeups, interrupted sessions and
BlueTool handling in interrupt and polling modes. The Wi-Fi suite includes the HCD descriptor cases and
[shared radio reader checks](../driver-wifi/src/tests.rs). Cold startup and pairing with Wi-Fi active remain part of final Pi verification.
