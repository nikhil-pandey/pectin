# Pectin Wi-Fi

[SDIO](src/sdio.rs) plans commands and clocks, reads the card information tuples and enumerates the
backplane. The [Rust fixtures](src/tests/sdio.rs) check fields, limits and device identities. The
[controller workload](src/tests/controller.rs) exercises the [BCM2712 host](src/sdio_host.rs) against
simulated registers, including voltage switching and restart. Both ports follow the driver and workload
in `drivers/wifi/sdio_bcm2712.cpp` and `tests/wifi/test_wifi_sdio_link.cpp` at `6a2d43a1`. The bus cases
keep the previous output after a failed discovery.

The [seven hosted link cases](src/link_host.rs) drive the production [station worker](src/link_ffi.rs)
against one [timed firmware model](src/link_host/firmware.rs). Both profiles exercise joins, hidden networks,
scan timing, DAT1 registration, packet flow and halt reporting. The [session](src/link_host/session.rs)
owns the controller and borrows the [virtual clock, interrupt and FIFO](src/link_host/radio.rs) on one thread.
The scenarios and their expected values follow `tests/wifi/test_wifi_link.cpp` at `88951d6f`.

`//tests/wifi:link_reference` uses independent [frame helpers](src/link_host/reference/frames.rs) and
[scan parsers](src/link_host/reference/scan.rs) translated from the CYW43455 headers at `8b43f3b2`.
`//tests/wifi:link_rust` uses the production [controller](src/control.rs) and [station](src/station.rs).
Both executables call their selected Rust implementation directly. Only the native driver uses the C++ class
and the SDIO host declarations.

The [SDPCM link](src/link.rs) waits up to one second for version 4, acknowledges mailbox and frame indications,
and remembers a firmware halt even if an ordinary command sees it first. Its [transport](src/link_ffi.rs) uses
the Rust backplane directly. The worker pins the host and card through shutdown and releases the command, receive
and aggregate buffers before the next radio reset. Both hosted profiles substitute the same scripted bus here.
The worker checks the current credit window and firmware flow bits before packing a data frame. It copies
the header, payload and transfer padding into one stack buffer and advances the sequence only after a successful
FIFO write. The reference profile retains its original 802.1D priority, flow and frame helpers.

[Receive](src/link_ffi/receive.rs) reads 64 bytes first and bounds the remaining transfer by the channel limit.
The worker updates credits from the descriptor and then from the validated aggregate header. It validates all
subframes before delivering the first one. [Firmware events](src/link_ffi/station/events.rs) update the association,
roaming and scan records on that same worker. Only the primary interface contributes scan results. Each report
borrows its SSID and information elements through synchronous join selection or WCL delivery. No controller
pointer or event dispatch method crosses the receive boundary.

[Station setup](src/link_ffi/station.rs) preserves the existing event mask, then enables the seven association
events and attaches the station only after all required commands succeed. Data delivery requires a primary
interface and a valid Ethernet frame. Before connection, the worker delivers only EAPOL. Both hosted profiles
call the Rust traffic receiver directly. The reference profile uses its own BDC and EAPOL parsers.

[Control commands](src/link_command.rs) share the worker's sequence with data frames. A single
[exchange](src/link_ffi/command.rs) waits up to 300 ms, processes pending frames before sending and matches the
reply by both command and request ID. The channel selector and output may share storage. A short reply writes
a trailing zero only when the caller allows it and the destination has room. The worker erases the full padded
PMK or key command immediately after the FIFO operation, including a failed write. Each service pass polls once
and drains up to 64 frames.

Each [scan](src/link_ffi/scan.rs) renews the card deadline, retains the six-second scan window and borrows
the target slices through completion. The worker waits for DAT1 when available and polls every 2 ms otherwise.
A blocked transmit gets another attempt after 1 ms. The interrupt latch and registration remain separate. The
hosted fixture uses its original registration limit and advances the virtual clock to the next frame or deadline.

[Join selection](src/link_ffi/station/join.rs) tries a supplied channel list twice before a full scan.
The worker ranks WCL candidates and builds the beacon while the firmware record is live. A selected AP
survives a later scan failure. The [host reference](src/link_host/reference/join.rs) retains the original
security element checks, primary channel calculation and join layout independently.

[Association](src/link_ffi/station/association.rs) checks the reported request length before copying the
negotiated RSN elements. A WPA2 roam must match the indicated peer, the firmware BSS and the current SSID.
After clearing keys the worker reads the peer again before publishing the new association.

[Station measurements](src/link_ffi/station/metrics.rs) preserve the signed dBm limits and firmware rate
units. The worker skips further nrate queries only after the firmware explicitly rejects one.
[Radio settings](src/link_ffi/station/settings.rs) keep the command order for power changes, query each
firmware channel before publication and clear the entire inventory if an individual query fails. The
endpoint lock still protects publication of the completed records.

The [key commands](src/link_ffi/station/keys.rs) track installed slots only after successful writes. A disconnect
ends pending external authentication before disassociating, then attempts to clear every installed slot even
if an earlier command failed. The [hosted reference](src/link_host/reference.rs) independently packs the original
firmware command records.

The [kernel adapter](src/sdio_ffi.rs) gives the worker exclusive command state. The interrupt filter
borrows only the stable controller mapping and can mask DAT1 during a command. The station must stay
in place from initialization until interrupt teardown. A failed CMD11 forces a power cycle and suppresses
further UHS offers on restart. The original delays and DDR50 selection follow the Raspberry Pi Linux
[voltage switch](https://github.com/raspberrypi/linux/blob/73f9ff1d14b6117a23b9e089aa1481598ac8eb66/drivers/mmc/core/core.c)
and [Pi 5 device tree](https://github.com/raspberrypi/linux/blob/73f9ff1d14b6117a23b9e089aa1481598ac8eb66/arch/arm64/boot/dts/broadcom/bcm2712-rpi-5-b.dts).
The controller retains programmed I/O for small, unaligned or unsupported DMA transfers and uses the
same private 64 KiB ADMA2 buffer otherwise.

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

The [WPA2 station](src/wpa2.rs) and [packet authentication](src/wpa2_auth.rs) use the key provided by
macOS for firmware 7.45.265. The [native session](src/link_ffi/station/endpoint/session.rs) follows
`drivers/wifi/wifi_native_boot.cpp` at `d7e0f1ed` and retains the existing platform AES block operation.
The worker ends the RX frame borrow before a key command can deliver another frame into the same buffer.
It keeps one pending reply for up to 100 blocked sends, wipes the original response after copying the required
fields and wipes each key copy after its command returns. The seed counter survives reset. The station waits for the
association request's RSN element before sending message 2. The [three original cases](src/tests/wpa2.rs)
cover both arrival orders, replacement of a pending message and a fresh join.
[P057](../../docs/issues/open/057-wifi-association-read.md) tracks missing firmware association data.

[Root discovery](../kernel-runtime/src/services.rs) checks `pi5_wifi`, samples the cached revision and issues
the six telemetry requests in their original order when the mailbox is ready. It calls the [Rust probe](src/link_ffi/probe.rs)
directly. The probe follows `drivers/wifi/wifi_cyw43455.cpp` at `0ef5b667`. The existing
`PECTIN_WIFI_NATIVE_RUNTIME` setting selects one long-lived station at build time. The optional diagnostic probe
pins the controller and card locally and releases its buffers before shutting down the host.

The [boot adapter](src/boot_ffi.rs) borrows each property under `/chosen` until its descriptor has been decoded.
The Wi-Fi reservation ends at the Bluetooth HCD. Firmware CRC32 excludes the last word's padding, and the
firmware tree is copied to RAM before parsing. [Mapping](../kernel-iokit/src/mmio.rs) performs aligned
volatile loads with the same post-load barrier as the Bluetooth driver. Both Wi-Fi builds use ten XNU
imports for this handoff, four for time and sleep, fourteen for interrupts, locks and waits, and one boot parser.
The native station adds its C++ constructor, fifteen Skywalk and two WCL imports. The debug station adds 35 BSD,
thread and locking imports. The build checks both groups independently of the full synthetic ABI inspection.

[DAT1](src/dat1_ffi.rs) follows `drivers/wifi/sdio_bcm2712_dat1.cpp` at `db5d1616`. The interrupt latches
a pending event under the simple lock. The worker checks that event and registers the deadline under
the same lock before blocking. The command worker alone drains the card, backs off on consecutive busy
rearms and restores the card interrupt mask. Teardown drains the handler before freeing the lock.

The [backplane](src/backplane.rs) owns F1 windows, the F2 FIFO, clock requests, CR4 and D11 resets
and TCM sizing. The [image loader](src/backplane_ffi.rs) retains the checks in `wifi_cyw43455.cpp`
and `cyw43455_firmware.cpp` at `e15c9aa1`. It verifies the chip, revision and interconnect before
enumeration, restores the prior clock request on identification failure and checks each TCM write
before releasing the processor. Reconstructing the controller after a power cycle clears its card window and core state.

[Radio startup](src/link_ffi/firmware.rs) follows `cyw43455_firmware.cpp` at `93214c84`. After the SDPCM handshake
the worker verifies firmware 7.45.265 and the board MAC, then sends regulatory data in chunks of up to 400 bytes.
The optional passive probe owns a separate DAT1 filter and registration. It completes teardown before releasing
the controller buffers, including on partial interrupt setup or scan failure.

[Native firmware startup](src/link_ffi/station/endpoint.rs) follows `wifi_native_boot.cpp` at `ad5e0632`.
Both startup and restart identify the controller, renew the deadline and read the verified board MAC before
uploading the firmware. The worker installs the receiver, roam handler and Skywalk service only after station
configuration succeeds. The polling loop still renews its own deadline through the native host interface.

The two native address getters may run during restart. The previous implementation copied six bytes without
synchronizing with the upload's output slot. Rust uses relaxed byte atomics on both sides because these getters
publish no other state and their callers have no verified sleeping contract. The initial registration reads the
address before restart is possible. The layout and publication point are unchanged. A getter could still observe
a mix of old and new bytes if the board MAC changes during a read. Check this during final hardware verification.

The [radio worker](../../drivers/wifi/wifi_native_boot.cpp) snapshots endpoint flags under the station lock.
[Power, address and country requests](src/link_ffi/station/endpoint.rs) follow the same sequence as
`drivers/wifi/wifi_native_boot.cpp` at `120255f4`. Rust borrows only the selected fields of the 26B131 endpoint.
The worker drops the lock before firmware commands, availability events and WCL notifications. An initial scan
inventory replaces the entire table. A country change publishes its replacement only when the new table has entries.
[Join policy](src/worker.rs) prefers a fresh request over a queued retry. A replacement reports the existing
link down before submission. Only a failed association can retry, at most twice. Once associated, a failure
before connect completion must reach macOS immediately. Later failures report link loss.

The [WCL reader](src/apple.rs) uses the same channel decoder for join candidates and received scan records.
The [join plan](src/apple_ffi.rs) lists each valid primary channel once in request order. Rust ranks
matching BSSIDs, restores a hidden network's name for the selected beacon and keeps the first candidate
for a failed submission. The worker holds the request and plan throughout the synchronous scan. The
hosted session supplies the scripted rank and records the reported name.

The [scan worker](src/link_ffi/station/endpoint/scan.rs) follows `wifi_native_boot.cpp` at `f7858d46`. The
registry validates the full request before queueing it. The worker sets `scan_running` under the endpoint lock
before reading the queued bytes. The registry refuses a replacement while that bit is set. An abort can only
cancel a pending scan. The worker releases the lock before firmware commands and WCL delivery. It samples noise
before and after a valid scan and uses the cached noise only for records with no reading. The
[scan decoder](src/apple/scan.rs) matches the original BSSID and SSID list. A directed name changes probing only.
The raw target arrays from `cyw43455_scan.hpp` remain in the malformed-input fixture under `cfg(test)` only.

The [schedule](src/worker.rs) selects the telemetry interval and the next wait. With DAT1 enabled, queued
receive work, more transmit work or a pending join retry takes another pass before interrupt rearming.
Blocked transmit waits 1 ms. The existing polling intervals apply if interrupts are unavailable or rearming
fails. The [worker wait](src/link_ffi/station/endpoint/telemetry.rs) follows `wifi_native_boot.cpp` at
`fc923d14`. It updates the cached signal and rates only for successful queries and confirms the current peer
before posting quality. Packet delivery can advance the worker's counters during a query. The worker takes
the reporting baseline again after the post. It converts a DAT1 deadline before sampling the absolute clock.
When idle polling depends on radio power, the worker now reads that flag under the setter's lock. The original
unsynchronized read would race a registry setter in Rust. The worker releases the lock before sleeping.
[Notifications](src/notifications.rs) preserve the association, SSID, link and connection event order.
The [WCL gate](src/wcl_ffi.rs) keeps each message live until the work loop copies the payload. Both
the gate action and message post require the 26B131 kernel bindings. A failed gate logs the event and
return code, then proceeds with the next notification as before.

The [packet path](src/skywalk_packet.rs) returns failed RX allocations to their pool and assembles up to eight
TX fragments. The [kernel adapter](src/skywalk_ffi.rs) accesses the packet buffers on the owning worker.
The [four transmit rings](src/skywalk.rs) and bounded 64-packet pass follow `wifi_native_skywalk.hpp` and
`wifi_native_boot.cpp` at `284415f8`. Both the main loop and the scan loop use that same worker. Producers append
under the endpoint lock. The worker locks only for selection and removal. It keeps the selected packet at the
head through assembly, radio submission and completion. A blocked send leaves the packet in its ring.

The worker publishes each packet count with a relaxed atomic store. The registry uses relaxed atomic loads
outside the endpoint lock. Neither side relies on a counter to publish any other state. These independent
snapshots avoid the previous unsynchronized receive count access. Only the native profile links the five
Skywalk operations exclusive to receive. The synthetic archive check retains all transmit operations used by
the remaining native entry points.

The [packet fixture](src/tests/skywalk.rs) checks RX transfers and cleanup, fragment offsets, retry and completion.
The [queue fixture](src/tests.rs) checks priority and ring limits. The [WCL fixture](src/tests/wcl.rs)
checks the channel and rate replies, scan and join requests, and synchronous beacon delivery from
`tests/wifi/test_wifi_native_wcl.cpp` at `873a302e`. Rust owns event identifiers, the published prefix
and the once-only completion flag. The station posts that prefix under the stock command gate.
The remaining [native workloads](../../tests/wifi/) cover the transport and supplicant.
The synthetic driver omits the native Wi-Fi worker. Build the complete 26B131 image before checking scans,
first association, retry, reconnect and roaming in the [final Pi pass](../../docs/rust-migration.md#final-pi-verification).

## Debug station

The [BSD station](src/link_ffi/station/debug.rs) follows `drivers/wifi/cyw43455_debug.cpp` at `a5fffc73`.
The worker owns SDIO and receives firmware events synchronously. The interrupt-safe packet lock protects the output
queue and link state. The sleepable request lock protects one pending ioctl and the wakeup address. Neither lock
spans firmware commands. An attachment failure waits for worker cancellation before freeing the station.

Build `//crates/driver-wifi:debug_ioctl_header` to produce `bazel-bin/crates/driver-wifi/cyw43455_debug_ioctl.h`.
The [generator](tools/debug_header.rs) reads the same [layout](src/link_ffi/station/debug/layout.rs) as the driver.
The generated file matches `drivers/wifi/cyw43455_debug_ioctl.h` at `a5fffc73` byte for byte. Clients can keep
including `cyw43455_debug_ioctl.h` with the generated directory on the include path. Version 6 retains the 1,624-byte
request, operation and status codes, and the association generation at offset 1,620.
