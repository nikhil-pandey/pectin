# BCM2712 display driver

This crate supplies monitor discovery, timing selection, HDMI link programming and scanout decisions to the
[display driver](../../drivers/display/). The native owners retain the outer display lock, framebuffer storage,
mapping caches and IOKit lifetimes. Display and audio share a Rust guard for the HDMI lock.

## Monitor and color workloads

[Firmware selection](src/modes/firmware.rs) follows `drivers/display/display_bcm2712.cpp` and
`platform/bcm2712/vc_mailbox.cpp` at `34eecb81`. The boot override and EDID take precedence. A valid
32-bit Stage-1 console at 1024×720 or above within the boot limits precedes the physical size query.
The driver then considers the remaining bounded console sizes before using 1920×1080. It checks HDMI
support for adoption only when a single output has a valid console at a different size. The software
page flip keeps VSYNC and offset updates in separate mailbox transactions.

The [framebuffer allocator](src/modes/firmware.rs) follows `587c489d`. It requests a single 32-bit buffer,
rejects a substituted mode or a range extending beyond 1 GiB, and preserves the firmware reply for
diagnostics. At boot it tries the requested size, 1920×1080 if different and finally 1024×768. Hot-plug
sends one candidate per call and logs each reply. The [shared mailbox code](../platform-mailbox-channel/src/display.rs)
also checks EDID block zero and restores display selection after blanking.

[Firmware scanout capture](src/modes/hvs.rs) follows `drivers/display/display_bcm2712.cpp` and the
settings request in `crates/platform-mailbox/src/display.rs` at `c3478aad`. It reads each firmware ID and
setting separately, then checks the matching C0 channel and rechecks the list before trusting the plane.
Both buffers must match the firmware modes, the primary must match the console, and the page-rounded
ranges must be disjoint. The [display driver](../../drivers/display/display_bcm2712.cpp) publishes both
records together. During hot-plug it samples the channel before taking the framebuffer lock and validates
the plane under that lock. Secondary cursor admission walks both the armed and executing lists.

The [DDC fixture](src/tests/ddc.rs) preserves the scripted reads, SCDC writes, register traces, byte guards,
rejected transfers and independent poll and time limits from `tests/drivers/monitor_controller_test.cpp` at
`064a5345`. The [EDID fixture](src/tests/edid.rs) carries over `edid_extension_test.cpp`, including both
DisplayID versions, all 2,048 malformed length, tag and version combinations, and the HDMI Forum count override.
It also checks the CTA metadata and the scan setting in IOAV word 19 from the HDR and scanout workloads.

[DDC access](src/edid_ffi.rs) follows `native/edid.hpp`, `drivers/display/bus_contract.hpp` and
`platform/bcm2712/vc_mailbox.cpp` at `89c628d3`. The display driver also owns the page mappings and
per-port EDID storage from `vc_mailbox.cpp` at `fc81d365`. It publishes the mapped address atomically and
takes a private snapshot for discovery, presence checks, additional blocks and each SCDC attempt.
The [kernel calls](src/kpi.rs) handle probe timing and both DDC and HDMI diagnostics.
[Discovery](src/ddc/discovery.rs) selects the requested controllers in order before
starting its timer. The [parser](src/modes/edid/blocks.rs) reads the first extension before deciding
whether to fetch more. A failed mapping or cache allocation still permits completing the initial blocks.
The cache retains the first two blocks and any partial extension reads for each port.

The same adapter handles startup and hot-plug discovery from `display_bcm2712.cpp` and `vc_mailbox.cpp`
at `e31de0ac`. Startup probes the known connector or both ports when the connector is unknown. A failed
DDC read or parse triggers a firmware request for block zero. The adapter preserves the DDC length until
the firmware block parses successfully. For an add-on display it borrows only the initialized 128-byte
prefix of the two-block scratch buffer.

The [hot-plug cases](src/tests/hotplug.rs) cover delayed detection, interrupted probes, monitor and port changes,
failed first EDID reads, add-on displays, unplugging and framebuffer retries. They use the monitor's own poll
interval and check the expected events and retry counts. Both connectors repeat the failed-read sequence.
The [mode and EDID cases](src/tests.rs) preserve the firmware framebuffer descriptors and full-frame swap
rectangles from `tests/drivers/hotplug_host_test.cpp` at `e004004e`.

The [notification table](src/hotplug/notify.rs) tracks the twelve send rights for each of sixteen clients.
The [driver](../../drivers/display/display_bcm2712.cpp) locks the table, passes the calling task and XNU's
async-reference routine to Rust and delivers notifications in slot order. It releases replaced or closed
rights after unlocking. The hot-plug cases check registration, disarming, release order and slot reuse.

The [color checks](src/scanout/tests/hdr.rs) preserve the matrix, filter, contrast, InfoFrame and cursor cases
from `tests/drivers/hdr_test.cpp` at `064a5345`. The [display driver](../../drivers/display/display_bcm2712.cpp)
compiles the [EDID and DDC layout assertions](native/edid_modes.hpp) against the mailbox records. The HDMI mode setter
uses the same [HDR packet builder](src/hdr.rs) as the color checks.

## Scanout

The [display-list cases](src/scanout/tests/planes.rs) check desktop and cursor scaling, clipping and underscan
against the expected HVS words for both HDMI ports and both C0 and D0 silicon. The
[scanout cases](src/scanout/tests.rs) cover compositing, surface history across clock wrap, swap completion,
redraws and per-client color changes. They preserve the portable cases from `tests/drivers/scanout_host_test.cpp`
at `11621787`. The [Rust sampler](src/scanout.rs) replaces the HVS grids in `drivers/display/inverse_grid.hpp`
and `drivers/display/sampling_grid.hpp` at that revision.

The [cursor cases](src/scanout/tests/planes.rs) and [color requests](src/scanout/tests/hdr.rs) from
`tests/drivers/scanout_host_test.cpp` at `2b661174` check wire offsets, input lengths, null buffers, unchanged
outputs on rejection, image reuse and volatile cursor uploads. The driver reads the shared IOSurface through a
native callback. Rust compares it with the private 128-by-128 shadow and writes the selected DMA bank one word
at a time.

The [list publisher](src/scanout/publication.rs) takes over cursor bank selection, plane emission, filter
loading and list arming from `display_bcm2712.cpp`, `cursor.hpp`, `hvs_plane.hpp` and `board_planes.hpp`
at `58257865`. It skips the active and pending lists, keeps their bitmaps available for scanout and emits
only a terminator when blanked. The [HVS adapter](src/scanout_ffi/publication.rs) orders the list and DMA
stores before the LPTRS write and reads latch status directly. With no active HDMI output an add-on can
still receive an updated cursor in the current bank.

The [cursor probe](src/modes/hvs.rs) replaces channel lookup and descriptor matching in
`drivers/display/display_bcm2712.cpp` and `hvs_layout.hpp` at `01db47e5`. It reads status before the head
and rejects out-of-range active heads. On a match with only the second scanout, the native owner restores
the primary address using the high bits read after the waits. The native loop keeps its five attempts,
20 ms pauses and first-pass channel logs. Each probe ends before the next sleep.

The [26B131 swap decoder](src/scanout/submission.rs) takes over the four update and disable bits, routed
layer checks, cursor visibility and surface history from `drivers/display/display_bcm2712.cpp` and
`cursor.hpp` at `143a8a5f`. The native client still claims its ticket, maps and retains IOSurfaces, and
commits the cursor before dropping the client lock for a blocking desktop swap. On success, Rust updates
only the named layers under the reacquired lock. The cursor shares the same native 32-bit pixel reader
as software scanout.

The [software-frame cases](src/scanout/tests/frame.rs) preserve the final canvas and legacy swap checks in
`tests/drivers/scanout_host_test.cpp` at `bffb5666`. [Rust](src/scanout/frame.rs) selects aligned pixel spans,
blends layers, clears odd-width frames and centers the boot image. The
[native accessors](../../drivers/display/scanout.hpp) read and write shared mappings for each validated span.
The boot cases at `e004004e` check every pixel in five pitched destinations and reject a short mapping
before writing. Both native row callbacks retain their compile-time boot marker checks in
[scanout.hpp](../../drivers/display/scanout.hpp).

[Presentation history](src/scanout/stats.rs) keeps the damage flags under the presentation lock. The sensor
thread reads the 19 independent counters with relaxed atomic loads. The [timing cases](src/scanout/tests/stats.rs)
from `tests/drivers/scanout_host_test.cpp` at `0016faa2` cover a 200-step fade, all seven copy results,
rejection before acquisition and repeated observations of the same display list.

The [redraw cases](src/scanout/tests.rs) from `tests/drivers/scanout_host_test.cpp` at `3a0fe65a` check the
10 ms grace period, mirrored display selection, a six-wake redraw, client closure and interrupted sleep.
The [native callbacks](../../drivers/display/display_bcm2712.cpp) sample display activity and sleep with the
swaps lock. Rust borrows the display and swap records only while polling under that lock.

The [text console](src/scanout.rs) releases and reacquires XNU's screen when a verbose boot moves to another
framebuffer. The first desktop presentation releases it once. The [console case](src/scanout/tests.rs) preserves
the 240, 320 and 135-column screen changes from `tests/drivers/scanout_host_test.cpp` at `11c64203`.

[Storage](../kernel-iokit/src/storage.rs) allocates the contiguous, write-combining framebuffer and checks its
segment and CPU mapping. The [native interface](../kernel-iokit/native/storage.hpp) supplies the IOKit calls
and store completion barrier. The [storage cases](../kernel-iokit/src/storage/tests.rs) preserve the six failure
traces, page rounding, release order and four in-place mode changes from
`tests/drivers/scanout_storage_test.cpp` at `e5c011b2`. The driver checks the record's layout and triviality
against the actual kernel declarations.

## HDMI transmitter

[Link synthesis](src/link.rs) chooses the divider, rate-manager count, word mode and drive profile.
The transmitter and audio readback use the same [HDMI parameters](../driver-audio/src/hdmi.rs) for
the 54 MHz reference, divider scale, packet offsets and scheduler status. The paired boot path calls
the Rust receiver check directly, replacing `drivers/display/receiver_gate.hpp` at `0186cf06`.
[PHY programming](src/link/phy.rs) applies that plan on either connector. It follows the sequence in
`drivers/display/phy_sequence.hpp` and `hdmi_kms_bcm2712.cpp` at `1082000a`. The nine PLL calibration words
and three lane profiles come from `phy_sequence.hpp` and `output_signal.hpp` at `852edf0a`.

The [native ABI](native/link_policy.hpp) lends each timing, target and result to the mode setter. The
[Rust register interface](src/link_ffi/mmio.rs) replaces the access callbacks from
`drivers/display/hdmi_kms_bcm2712.cpp` at `b9ab399f`. Startup clears the gates at offsets
`0x04` and `0x00`, in that order, before programming
the PHY and rate manager. Rust checks the register windows, calibration span, repeated
destinations and 17,003 µs delay budget at compile time. The
[board table](../../drivers/display/display_bcm2712.cpp) checks both ports' aperture sizes.

[Register acquisition](src/link/apertures.rs) follows `drivers/display/display_apertures.hpp` and
`display_session.hpp` at `8d93c49b`. It identifies the silicon from HVS before acquiring the three shared
and seven per-port windows in order. Each successful map must expose a valid region. Failed requests keep
previous mappings available for a retry. Rust takes addresses from the board table and uses the shared
[16 KiB page calculation](../kernel-io-pages/src/lib.rs) before the native mapping call.

[Mode preparation](src/link/prepare.rs) follows `drivers/display/board_mode.hpp`, `board_timing.hpp`,
`board_clock.hpp`, `output_signal.hpp`, `board_planes.hpp`, `display_session.hpp` and
`hdmi_kms_entrypoints.inc` at `521ceb41`. Rust clears the reports before admission, snapshots the timing
after mapping and stages all images before reserving clocks. The
[transaction](src/link_ffi/transaction.rs) at the native boundary follows
`drivers/display/hdmi_kms_bcm2712.cpp` at `51663b3b`. It releases the caller's timing before notification
and retains the snapshot and images through the subsequent register writes. Register images are written field by field to keep the freestanding build free of
bulk copies that use XNU's reserved x18.

At offset `0x190` Rust checks that the mapping is still valid. Failure ends the sequence with the earlier
writes intact. On success Rust clears bit zero, waits 3 µs, then sets the bit using the same register snapshot.
It opens the gates 17 ms apart. The HDMI lock covers the mode setter's volatile accesses, barriers and waits.
The [IOKit mappings](../kernel-iokit/src/mmio.rs) retain the 32-bit device access widths and ARM barriers.
The cursor can independently use HVS. SCDC writes take a private controller snapshot at each attempt.
Whether an EDID probe can overlap a transfer remains open in [P133](../../docs/issues/open/133-hdmi-ddc-ownership.md).

The [pixel pipeline](src/link/pipeline.rs) follows `drivers/display/pixel_pipeline.hpp` and `rgb_identity.hpp`
at `852edf0a`. It programs both progressive fields, announces the packer depth, samples PixelValve control
again after disabling the valve and installs the six RGB identity words before enabling the FIFO. The PHY
and pixel programs retain Cam396’s Project Malum credit and [MIT license](../../third_party/licenses/cam396.txt).

[Output confirmation](src/link/completion.rs) follows `drivers/display/output_completion.hpp` and its
packet, FIFO and wait helpers at `8e44528e` under the same credit. After unblanking, Rust
checks the scheduler up to 201 times and each packet state up to 51 times. An unconfirmed HDR packet logs
a warning before AVI. A missed AVI check stops startup. The two FIFO pulses use a single initial snapshot
and up to 11 subsequent samples. Only the sampled waits contribute to the report. A confirmed mode alone
does not release either framebuffer.

The [stop sequence](src/link/completion.rs) follows `drivers/display/output_engine.hpp` and its producer
and wait helpers at `7f3b66e4`. A null startup record requests shutdown. Even if the valve stop fails or
all six samples miss, the driver drains and blanks, resets the active scaler channel, closes both PHY
gates and retires the receiver configuration. It drops the clock reservation only after a confirmed stop.

[Clock preparation and application](src/link/clocks.rs) follow `drivers/display/display_session.hpp` and
`checked_clocks.hpp` at `7b7c7614`. The [shared VideoCore channel](../platform-mailbox-channel/README.md)
checks the maximum and reserved rates before the notification callback. The driver requests M2MC, pixel BVB
and display clocks in that order after shutdown. It skips a zero display-rate write but still enables the
clock. A rejected request or changed rate stops the sequence without rolling back earlier writes.

[Plane selection](src/link/selection.rs) preserves the DVP reset and HVS6 descriptor setup from
`drivers/display/output_engine.hpp`, `descriptor_setup.hpp` and `hvs_layout.hpp` at `751833ff`. The reset
uses a single snapshot and two 10 µs delays. Both ports share one scaler setup. Rust writes all ten
descriptor words, calls the native `dsb sy` barrier, selects the list and saves its eight-word prefix
for the cursor before restarting the channel. The Rust [mode setter](src/link_ffi.rs) borrows the engine
only after acquiring the shared [HDMI lock](../kernel-iokit/src/lifetime_mutex.rs). It keeps the same guard
through notification, the receiver handshake, register programming and the final report.

The [SCDC handshake](src/link/sink.rs) and [DDC writer](src/ddc.rs) follow `native/sink.hpp`,
`drivers/display/output_engine.hpp` and `platform/bcm2712/vc_mailbox.cpp` at `6799de16`.
Each attempt takes a private snapshot of the cached controller mapping. Preparation and retirement allow
three writes each, with 6 and 12 ms between attempts. A high-rate link gets up to six live attempts even
after an initial acknowledgement. Either phase can confirm the configuration. The HDMI lock covers these
attempts. As at `6799de16`, a monitor probe may precede display change admission. Whether the probe can
overlap a live transaction on the same DDC controller remains unverified.

The [locked transaction](src/link/drive.rs) follows `drivers/display/output_engine.hpp`,
`display_session.hpp` and `paired_start.hpp` at `67c66f0e`. After acceptance, a single-display
transaction uses the mode owner's optional [notification records](src/link_ffi.rs). Following
`drivers/display/display_bcm2712.cpp` at `8f19ba29`, Rust [invalidates primary audio](../driver-audio/src/generation.rs)
before reading the byte count. Both ports can [clear reused storage](../kernel-iokit/src/storage_ffi.rs)
before shutdown. Boot and paired starts skip the notification. Both displays stop before a paired clock change,
secondary first. They restart primary first. Every failure retains earlier effects and blocks later
steps. Only two confirmed startups can publish a paired mode. The [paired-start cases](src/tests/kms.rs)
retain all five failure positions, success and rejection without a clock plan.

The [Rust KMS cases](src/tests/kms.rs) and [mode matrix](src/tests/kms/timings.rs) cover timing and storage
limits, the three drive profiles, the 60 → 120 → 60 Hz transition, SCDC writes, HDR10 and SDR packets and
both revisions' primary HVS words. The [register model](src/tests/kms/model.rs) carries the same hardware
state between requests as `hdmi_kms_notify_test.cpp` at `f0ea123c`. The [wait matrix](src/tests/kms/waits.rs)
preserves 128 wait combinations, 8,192 FIFO histories and 176 all-low FIFO cases per supported chip and port.
The expected HDR, AVI and HVS words come from the C++ builders at `5466c56a`.

The [admission cases](src/tests/kms/admission.rs) preserve the ten failed mappings and retries, the
unsupported revision, disabled mode setter, invalid port, notification order and caller and result reuse
from `tests/drivers/hdmi_kms_notify_test.cpp` at `2160ada4`. Each former process starts with a fresh board.
The model uses the shared IOKit lock publication and guard, [mailbox transport](../platform-mailbox-channel/src/transport.rs)
and SCDC writer. The native adapter checks the bank order and Rust checks both DDC addresses at compile time. The optional
C++ lock guard check now runs in the [storage harness](../kernel-keystore/src/nvstore_host/locks.rs).
The [forced rejections](src/tests/kms/rejection.rs) preserve the missing AVI, empty plan and invalid profile
cases from `hdmi_kms_notify_test.cpp` at `521ceb41` on both chips and ports. The
[runner](../../tests/drivers/run_hdmi_kms_notify.sh) builds and runs the Rust display and IOKit cases.
Execution remains pending. Defer live modesets, hot-plug and paired-output checks on the
8 GB Pi 5 to the [final Pi pass](../../docs/rust-migration.md#final-pi-verification).
