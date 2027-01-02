# Pectin Wi-Fi

[SDIO](src/sdio.rs) plans commands and clocks, reads the card information tuples and enumerates the
backplane. The [Rust fixtures](src/tests/sdio.rs) check fields, limits and device identities. The
[native link fixture](../../tests/wifi/test_wifi_sdio_link.cpp) exercises the BCM2712 host against simulated
registers, including voltage switching, restart and the results returned after a failed discovery.

[Board configuration](src/firmware.rs) reads the Wi-Fi alias and unicast address through the
[shared tree reader](../platform-firmware/src/fdt.rs), then replaces the NVRAM template address while retaining
calibration order and duplicate entries. The [board workload](src/tests/board.rs) carries the cases from
`tests/wifi/test_wifi_sdio.cpp` at `0666e381`. The original readers were `drivers/wifi/wifi_board_fdt.hpp` and
`drivers/wifi/cyw43455_nvram.hpp`. The public packing cases build with `//crates/driver-wifi:unit`.
[The local runner](../../tests/wifi.sh) supplies calibration data and each modified Pi device tree directly to
the compiled workload, keeping private inputs outside Bazel.

[Station frames](src/tests/frames.rs) cover association records, roaming, packet aggregation and firmware scans.
[Protocol records](src/tests/protocol.rs) cover the boot descriptor, SDPCM and BCDC headers, availability,
capabilities and signal measurements. Both groups call the same Rust record writers and parsers as production.
These cases replace the remaining SDIO fixture from `tests/wifi/test_wifi_sdio.cpp` at `175d7bb3`.

The [boot adapter](src/boot_ffi.rs) borrows each property under `/chosen` until its descriptor has been decoded.
The Wi-Fi reservation ends at the Bluetooth HCD. Firmware CRC32 excludes the last word's padding, and the
firmware tree is copied to RAM before parsing. [Mapping](../kernel-iokit/src/mmio.rs) performs aligned
volatile loads with the same post-load barrier as the Bluetooth driver. Both Wi-Fi builds use ten XNU
imports for this handoff. The native station adds fifteen Skywalk and two WCL imports.

The [radio worker](../../drivers/wifi/wifi_native_boot.cpp) snapshots endpoint flags under the station lock.
[Join policy](src/worker.rs) prefers a fresh request over a queued retry. A replacement reports the existing
link down before submission. Only a failed association can retry, at most twice. Once associated, a failure
before connect completion must reach macOS immediately. Later failures report link loss.

The [WCL reader](src/apple.rs) uses the same channel decoder for [join candidates](../../drivers/wifi/wifi_native_join_worker.cpp)
and received scan records. A join scans each valid primary channel once in request order. Scan delivery
honors the original BSSID and SSID list. A single directed name changes probing only. The worker retains
the request bytes and channel array until the final synchronous callback returns.

The [schedule](src/worker.rs) selects the telemetry interval and the next wait. With DAT1 enabled, queued
receive work, more transmit work or a pending join retry takes another pass before interrupt rearming.
Blocked transmit waits 1 ms. The existing polling intervals apply if interrupts are unavailable or rearming
fails. Native code owns the clock, interrupt operations and packet and key storage.
[Notifications](src/notifications.rs) preserve the association, SSID, link and connection event order.
The [WCL gate](src/wcl_ffi.rs) keeps each message live until the work loop copies the payload. Both
the gate action and message post require the 26B131 kernel bindings. A failed gate logs the event and
return code, then proceeds with the next notification as before.

The [packet path](src/skywalk_packet.rs) returns failed RX allocations to their pool and assembles up to eight
TX fragments. The [kernel adapter](src/skywalk_ffi.rs) accesses the packet buffers on the owning worker.
The station sends the populated prefix through the radio, then hands the result to Rust for completion.
A blocked send leaves the packet in its ring. Native Wi-Fi imports 15 Skywalk methods from XNU.

The [packet fixture](src/tests/skywalk.rs) checks RX transfers and cleanup, fragment offsets, retry and completion.
The [queue fixture](src/tests.rs) checks priority and ring limits. The [WCL fixture](src/tests/wcl.rs)
checks the channel and rate replies, scan and join requests, and synchronous beacon delivery from
`tests/wifi/test_wifi_native_wcl.cpp` at `873a302e`. Rust owns event identifiers, the published prefix
and the once-only completion flag. The station posts that prefix under the stock command gate.
The remaining [native workloads](../../tests/wifi/) cover the transport and supplicant.
The synthetic driver omits the native Wi-Fi worker. Build the complete 26B131 image before checking scans,
first association, retry, reconnect and roaming in the [final Pi pass](../../docs/rust-migration.md#final-pi-verification).
