# Native driver, board and kernel functions

At `3e51b0ea` [AppleSMC, HID temperature, DVFS, mailbox and station startup](rust-migration.md#sensors-clocks-and-metal-fixtures)
run through Rust. The sensor object retained 69 imports. Byte-wise reads and writes for unaligned selector data
and direct telemetry output avoid compiler-generated copies that use the reserved XNU register x18.
The governor keeps the 5,000 ms watchdog ahead of AVS publication. ARM and V3D transactions use the
same mailbox lock. Native Wi-Fi still needs the 26B131 slot data and final radio verification.

At `7b1258d1` the [USB and HID services](rust-migration.md#usb-hid-radio-and-render-passes) use the runtime
archive. USB is reachable from XNU before startup. The [import audit](../kernel/interfaces/build.py) checks
the complete USB entry set independently, including the descriptor slots and MSI frame. The work loop alone
owns the button history. The interrupt handler acknowledges only GPIO 20 and arms the one-millisecond timer.
Rust reads the reported level atomically. The [Skywalk adapter](../crates/driver-wifi/src/skywalk_ffi.rs)
uses the existing endpoint lock and preserves independent transmit counter snapshots.

At `a5fffc73` [startup storage, EAN, GPIO and radio](rust-migration.md#startup-storage-radio-and-rendering)
build into the runtime. The boot-media workload and Wi-Fi profiles no longer need native classes.
The [firmware mapping](../crates/driver-storage/src/startup/tree.rs) reads aligned words before the load
barrier and releases both IOKit objects. Firmware selection and EAN publication remain independent of
the early PCI queries. The [mailbox owner](../crates/platform-mailbox-channel/src/channel/device.rs)
keeps a single service lock and the interrupt wait ordering. Hardware verification remains deferred.

At `78de17a` the 26B131 driver, early boot and CPU bindings still select **2,346 named C or C++ definitions**.
Since that snapshot, [reviewed Rust ports](rust-migration.md#integration-and-test-record) have taken over
radio firmware validation, UART queue operations, startup property collection,
[Skywalk scheduling](rust-migration.md#skywalk-and-storage-follow-up),
[expansion header targets and journal decisions](rust-migration.md#graphics-drivers-and-boot-image).
Native code still clears the queue during initialization, maps firmware, allocates target records, calls the
system UUID parser and commits journal updates. The [follow-up](rust-migration.md#installer-firmware-cpu-and-metal-transfers)
moved version and memory replies, CPU sampling, power rails, EL1 arithmetic and IRQ ownership into Rust.
The [next ports](rust-migration.md#partition-maps-render-attachments-and-driver-events) moved fan polling,
GPIO events and floating-point operand selection. The [host converter and EL1](#early-boot-and-cpu-support)
now share A76 classification in Rust. The [display driver](#display-and-hdmi-audio) now parses EDID blocks
and assembles monitor timings in Rust. The native mailbox caller still controls DDC transfers.

At `f9ad0b0`, [platform-firmware](../crates/platform-firmware/src/fdt.rs) took over the bounded property
parser from Wi-Fi. A [firmware tree](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/crates/platform-firmware/native/tree.hpp) lends its data pointer and
byte length. Fan and LED discovery, both HEVC identity operations and four RP1 operations read it directly.
The [native Wi-Fi adapter](https://github.com/nikhil-pandey/pectin/blob/a5d53521405a3f4f5d28b64721807b3ec88dda46/crates/driver-wifi/native/board.hpp) still serves C++ users. The separate
pre-MMU console and USB shim retained their own reader until `77c7f53b`.

See [host integration after `3d268fa`](rust-migration.md#host-integration-after-3d268fa),
[storage, networking and graphics after `fb64a6e`](rust-migration.md#storage-networking-and-graphics-after-fb64a6e),
[the hosted fixture changes](rust-retirement.md#changes-after-062db75) and
[graphics layout and display inputs](rust-migration.md#graphics-layout-and-display-inputs) for revisions and checks.
The [current interfaces](rust-ffi.md#current-interfaces) track the remaining calls across the native boundary.
The source counts remain those of `78de17a`. All hardware workloads
in this audit belong to the [final Pi pass](rust-migration.md#final-pi-verification) after the complete code
migration and host integration.

This is a source audit. The [migration record](rust-migration.md#scope-and-status) tracks integration, host evidence,
Pi verification and [dependency retirement](rust-retirement.md) separately. The counts include inline helpers,
templates, compile-time checks and wrappers of Rust calls. A selected definition can disappear during compilation
or linking. Use the named work below to plan a port. Counting every selected definition as unfinished Rust work
would overstate the backlog.

At `1f9f7cc`, the [mailbox](../crates/platform-mailbox/README.md) drives decoder clock votes,
14 boot reads, six runtime readings and thermal transitions. The channel lock covers the final
temperature check on a decoder vote. Its predicates must remain non-reentrant and cannot panic.
CPU reports follow the locked request. Native code retains lock ownership, mappings and logging.

The [governor](../crates/driver-power/src/dvfs/reporting.rs) now computes deadlines and the next sleep
interval from the same wakeup. The native worker provides the readings and logs the summary before Rust
resets the window. The [Ethernet queue initializer](../crates/driver-ethernet/src/ring/queues.rs) preserves
all four allocation calls, conditional mapping of the complete set and parked queues. Native code owns DMA mappings
and barriers. Reclaim must end its tail borrow before the driver can restart an attached interface.
[Recovery](../crates/driver-ethernet/src/ring.rs) checks the pending kick again after that wakeup.

## Serial and disk provider ownership

At `29bbbd5f` the [I²C and SPI owner](../crates/driver-gpio/src/bus.rs) supplies the mapping, lock and pending
flag directly to the handlers. Inspection confirmed vectors 9 and 10, mask offsets 0x30 and 0x2c and RP1
acknowledgment before wakeup. The GPIO and serial objects passed separate 17 and 40 import checks.

The [serial service](../crates/driver-serial/src/service.rs) at `a31741f9` uses the same 16 method slots
as the existing serial superclass profile. The two synthetic builds produced identical serial owner objects
with 40 imports. Inspection confirmed the interrupt status read and clear, active check, pump, RP1 acknowledgment
and wakeup inside the lock. Waiters enroll before unlocking and reacquire the lock after interruption.
[First-interrupt timing](issues/open/124-serial-startup.md) still needs hardware verification.

The [EAN probe](../crates/kernel-keystore/src/ffi/store/registry.rs) at `1bee1c16` preserves recorded UUID
precedence, explicit BSD partition validation, unique parent matching and the bounded wait for a single media
object. Both synthetic links checked 37 imports for this owner, including eight native controller methods.
The fixture calls its registry, clock and raw storage methods directly.

## Direct startup and journal ownership

At `5b434c1a` [services](../crates/kernel-runtime/src/services.rs) call Bluetooth, Ethernet, NVRAM, power,
RTC, sensors, the keystore, RP1 and BCM2712 publication through Rust. The two diagnostic links checked
the native imports individually. The discovery port retained the 38 generated method-table words in each
configuration and a single copy of each of ten reviewed shared states. FlagM clears 131,072 bytes before
publishing with a release store. The board owner retains the ordered 32-bit register read and nine XNU imports.

The [EAN journal](../crates/kernel-keystore/src/ffi/store/transaction.rs) synchronizes data before metadata
and publishes after both writes succeed. The [recovery path](../crates/kernel-keystore/src/ffi/store/recovery.rs)
checks both copies and their images. The native service supplies nine synchronous operations in a 72-byte record.
The separate ARM64 [freeze diagnostic](../crates/kernel-runtime/src/freeze_probe.rs) passed Clippy and the
kernel instruction and seven-import checks. It saves and restores DAIF and never acknowledges an interrupt.

## Hosted driver workloads

At `9e1c4629` [boot media](../crates/driver-sdhci/src/bootdev_host/disk.rs) and the SDHCI tests
share the PIO model. Both paths call the same checked controller transfer logic. At `164adca9` the
[slot fixture](../crates/kernel-runtime/src/startup_host/addon.rs) links the real root search in both
layouts. The Rust startup adapter clears 16,384 FlagM words before the existing release store.

At `6df2dc11` the [EAN fixture](../crates/kernel-keystore/src/nvstore_host.rs) began using the
[mailbox simulator](../crates/platform-mailbox-channel/src/channel/simulation.rs) through the same
Rust board acquisition and cache as the driver. A 64-byte constant copy drew in a compiler `memcpy`
using XNU's reserved `x18`. At `34b48fb3` the [channel](../crates/platform-mailbox-channel/src/channel.rs)
populates the same 16 words in place. The freestanding keystore passed import and instruction inspection.
The hosted build keeps the constructor and destructor of the real optional IO lock available to the
[Rust check](../crates/kernel-keystore/src/nvstore_host/locks.rs). Both return the object pointer on ARM64 Darwin.

At `88951d6f` both [Wi-Fi profiles](../tests/wifi/BUILD.bazel) use the same virtual clock, radio,
firmware and packet order. The remaining [C++ source](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/tests/wifi/test_wifi_link.cpp) constructs
and destroys the radio objects, accesses private DAT1 state and inline methods, and checks ABI constants.
Both profiles linked on ARM64 Darwin and Linux, including sanitized native objects on Linux.

## Board identity and network registration

At `89e2d63a` the [display reader](../crates/driver-display/src/edid_ffi.rs) combined DDC discovery and
parsing. Firmware supplies the base block after a failed read or parse. An add-on with only the first
128 bytes initialized never lends the second half of its cache to the parser.

At `f64185cc` the [WPA2 worker](../crates/driver-wifi/src/wpa2.rs) retained the original message order,
replay comparisons, reply fields, native AES block operation and volatile erasure. The [three cases](../crates/driver-wifi/src/tests/wpa2.rs)
call Rust directly. A separate source review compared the station and existing assertions with
`d80e0da6`. No handshake ran. [P057](issues/open/057-wifi-association-read.md) remains open.

At `5d9d7a42` the [identity workload](../crates/kernel-keystore/src/identity/tests.rs) retained the
prefilled output case and both padding ranges in the 92-byte comparison. At `7d20ba5a` the [reader](../crates/kernel-keystore/src/board.rs)
accesses the shared board channel directly. Startup completes the first read before registering AES.
Only an absent MAC requires Ethernet. An unavailable identity stays unavailable for the boot.
The private read clears all 16 words of DMA under the mailbox lock even when no reply arrives.
Rust also erases the local frame and the full input record. The immutable result is published before
logging. The disk fixture supplies its original inputs at the property boundary. Inlining GPT header
construction and using bounded word copies keeps the freestanding memcpy and reserved x18 out of the object.

At `33de758c` [en0 registration](../crates/driver-ethernet/src/registry.rs) acquired the controller,
interface and link-property updates. The native owner still supplies ifnet and shutdown methods.
The two diagnostic links matched the original combined imports and property names. At `90a38f77`
[RP1](../crates/platform-rp1/src/controller.rs) owns the configuration lock, PCIe2 discovery, interrupt
mapping, relay and acknowledgement. The [IOPCIDevice service](../crates/platform-rp1/src/service.rs)
shares the mandatory IOKit registration path. The fan receives the published base address directly.
Both local links checked 32 kernel imports. The Stage 1 object remained byte-identical.

## Radio image and HVS publication

At `479af8a5` the [backplane](../crates/driver-wifi/src/backplane.rs) owns the F1 window, F2 FIFO, ALP,
chip 4345 revision 6 discovery and the CR4 and D11 resets. A failed CMD52 invalidates the window.
A failed CMD53 retains the window. The [loader](../crates/driver-wifi/src/backplane_ffi.rs) checks
the reserved image, stages each 4 KiB transfer with readback and writes the NVRAM token and release
vector. Three station owners no longer supply discovery callbacks. The expected 7.45.265 descriptor
still covers 609,309 binary, 2,074 NVRAM and 2,676 CLM bytes with CRC32 `0xce06ea3c`.

At `c348f3db` the [WCL plan](../crates/driver-wifi/src/apple_ffi.rs) borrows a single association message
for the synchronous join. It preserves channel order, first-candidate failure notification, hidden names,
candidate rank, RSSI tie breaks and the winning beacon. The hosted link fixture still supplies synthetic
ranking and report hooks. Only the native registry needs the generated 26B131 slots to finish the link.

At `01db47e5` the [publisher](../crates/driver-display/src/scanout_ffi/publication.rs) writes the filter,
one of three 48-word plane lists and the terminator before DSB SY and the 12-bit LPTRS update. At
`143a8a5f` the [monitor](../crates/driver-display/src/monitor_ffi/hvs.rs) reads bounded channel heads
and matches the alternate scanout. The native caller still owns the five attempts and waits. At
`34eecb81` [swap submission](../crates/driver-display/src/scanout/submission.rs) preserves placement,
cursor observation, the unlocked present and guarded completion. [P134](issues/open/134-desktop-placement.md)
tracks the existing potential overlap between desktop placement and a hot-plug reset.

At `587c489d` [boot selection](../crates/driver-display/src/modes/firmware.rs) preserves the explicit
boot mode, preferred mode, conditional Stage 1 adoption and firmware size query. The first display
can map to either DDC port. VSYNC and offset remain separate transactions even when VSYNC fails.
Both Darwin architectures linked the affected display workloads. Hardware timing remains open.

At `e31de0ac` [framebuffer and EDID messages](../crates/platform-mailbox-channel/src/display.rs) moved
into the shared channel crate. Boot requests one 32-bit buffer at the requested size, then 1920×1080
unless already tried, then 1024×768. Hot-plug supplies one candidate at a time. The 1 GiB upper limit
and strict width and height checks remain. Selected output blanking holds one mailbox lock through
selection, blanking and restoration.

## SDIO2, DAT1 and monitor access

At `db5d1616` [Rust](../crates/driver-wifi/src/sdio_host.rs) replaced the controller and
[register workload](../crates/driver-wifi/src/tests/controller.rs) from `6a2d43a1`. The six startup
and restart scenarios retain both failed voltage switches, high-speed and DDR50 negotiation,
clock ordering and power-cycle counts. The [bus workload](../crates/driver-wifi/src/tests/sdio.rs)
still checks that truncated MANFID publishes the pointer alone and a failed EROM leaves the prior
record intact. The first ARM64 link used a compiler copy helper that touches x18. Separate 12-byte
records and explicit PIO byte extraction eliminated both calls. The final object passed the register,
runtime and import checks. Hosted Clippy and freestanding Clippy against registration-only IOKit passed.

At `23577acf` the [interrupt filter](../crates/driver-wifi/src/dat1_ffi.rs) shares only its own lock,
latch, count and the initialized mapping. The worker retains command ownership, the interrupt-enable
snapshot, the busy-rearm count and cleanup state. The native link fixture still supplies its own clock
and interrupt source. Verify the actual DAT1 latch, unregister, ADMA2 and firmware restart on hardware last.

At `0186cf06` the [DDC controller](../crates/driver-display/src/ddc.rs) replaced native register callbacks.
One EDID entry handles partial records and preference selection. At `c3478aad` shared
[HDMI constants](../crates/driver-audio/src/hdmi.rs) replaced three headers without changing the
four affected ARM64 instruction streams. At `58257865` the [HVS snapshot](../crates/driver-display/src/monitor_ffi/hvs.rs)
uses shared mailbox operations for display IDs and settings, checks linear planes and rejects overlap.
Both diagnostic links and the two Darwin display and audio architectures built.

## HDMI registers

At `89c628d3` the [register adapter](../crates/driver-display/src/link_ffi/mmio.rs) uses IOKit mappings
under the shared HDMI lock. The display service keeps its board table, layout assertions and log sinks.
The former KMS implementation and header at `4f471a1f` left the tree. Both ARM64 diagnostic links select
100 display, 25 audio, eight IOKit and 16 mailbox functions. Inspection retained DMB ST, store and DSB SY,
load and DMB LD, and the separate display-list barrier. Both Darwin harnesses and both ARM64 storage
variants linked. The [DDC ownership question](issues/open/133-hdmi-ddc-ownership.md) remains open.

## WCL and HDMI admission

At `2160ada4` the shared Rust lifetime mutex serializes both single and paired HDMI transactions.
The draft and image interfaces and guard export are gone. At `b9ab399f` the
[admission workload](../crates/driver-display/src/tests/kms/admission.rs) owns the 40 bank-mapping retries,
unsupported board and port cases, DVI reuse, caller updates, SCDC and strict mailbox replies. The optional
lock check stayed with the [NVStore workload](../crates/kernel-keystore/src/nvstore_host/locks.rs).
Both Darwin Rust links and both ARM64 NVStore builds passed.

At `b0ef3e73` eight [WCL cases](../crates/driver-wifi/src/tests/wcl.rs) retain named scans, join candidates,
flags and single completion. At `84cc68d8` [Rust delivery](../crates/driver-wifi/src/wcl_ffi.rs) orders
station and scan events through the native command gate. The six remaining radio sources outside the
registry compiled with diagnostics off and on. Check delivery and association on the reference board last.

## Radio handoff and HDMI modes

At `ff98ba3d` the [SDIO records](../crates/driver-wifi/src/tests/protocol.rs) and
[station frames](../crates/driver-wifi/src/tests/frames.rs) replaced the last cases in the SDIO fixture.
Null destinations, short buffers, failed descriptor publication and reuse of output storage are checked
by the same Rust functions as the driver. The two comparison targets and dead registry variants are gone.

At `81002ff0` the [Wi-Fi boot path](../crates/driver-wifi/src/boot_ffi.rs) takes the two `/chosen`
properties, checks the padded spans and reads mapped words through [Mapping](../crates/kernel-iokit/src/mmio.rs).
It copies the firmware tree before parsing. Both diagnostics modes compiled the boot worker, firmware,
radio, link and debug sources for ARM64. The native registry needs the private 26B131 slot generation.
Verify cold upload, MAC identity, scans and reconnect alongside Bluetooth on the reference board.

At `f0ea123c` [mode preparation](../crates/driver-display/src/link/prepare.rs) checks both results before
clock or display writes. The [KMS matrix](../crates/driver-display/src/tests/kms.rs) at `8f19ba29`
covers forced rejections, 11 timing examples, refresh and depth transitions, 128 wait combinations,
8,192 FIFO histories and 176 all-low starts per chip and port. Both diagnostics builds preserved the
display object bytes in that fixture move. At `51663b3b` the mode change invalidates audio via
[the shared generation transition](../crates/driver-audio/src/generation.rs) and clears scanout via
[IOKit storage](../crates/kernel-iokit/src/storage.rs). Keep live audio timing, display hotplug and the
physical mailbox and SCDC transactions for the final Pi pass.

## Bluetooth registration and network queues

At `e10fc28b` one [Bluetooth entry](../crates/driver-bluetooth/src/ffi/register.rs) replaced 18 exports.
The startup path lends 15 checked IOSerialFamily method slots and the table length. The six mailbox
reads, C0/D0 pin layout, two attempts, interrupt relay and worker-before-publication order remain.
Both modes matched all 49 XNU imports including shared registration and all 27 log strings at `7b7c7614`.
The [runtime crate](../crates/kernel-runtime/src/ffi.rs) supplies the four-argument sysctl entry from
`559993aa`. The kernel linker retains it explicitly because XNU calls it directly.

At `f44f76ea` the [Skywalk packet path](../crates/driver-wifi/src/skywalk_packet.rs) validates up to eight
fragments. The [native station](../drivers/wifi/wifi_native_boot.cpp) sends the assembled bytes between
the Rust assembly and completion calls. A blocked send leaves the ring untouched. The Rust inspection
object matched the previous 15 Skywalk imports in both modes. Both station objects compiled. Compiling
the full registry still requires `wifi_native_boot_slots.hpp` generated from the private kernelcache.

Through `521ceb41` Rust requests [firmware clocks](../crates/platform-mailbox-channel/src/clock.rs),
[acquires register windows](../crates/driver-display/src/link/apertures.rs) and
[drives both outputs](../crates/driver-display/src/link/drive.rs). The native display lock still
protects the notification. Keep [DDC serialization](issues/open/133-hdmi-ddc-ownership.md) open.

## UART and HDMI

At `fc0a0f46` both ARM64 builds checked the 1,048-byte service layout. The
[worker](../crates/driver-bluetooth/src/worker.rs) ends its queue borrows before sleeping or publishing.
The [UART workload](../crates/driver-bluetooth/src/tests/worker.rs) retains packet splits in both IRQ
and polling modes, half-sent commands, full rings, truncated packets and BlueTool. At `2a103aa8` the
[boot transport](../crates/driver-bluetooth/src/ffi/boot.rs) releases the property before mapping, powers
the controller on each attempt and shares the [timer](../crates/kernel-iokit/src/timer.rs) with the fan.
The native thread still coordinates board identity, interrupt setup and publication at that revision.

The [audio slot workload](../crates/driver-audio/src/link/tests/packet.rs) at `852edf0a` covers the
three guard failures, 56 packets per channel pair and 1,680 interruptions. It uses the production page
mapper and lock guard. Through `7b7c7614` Rust emits the PHY and pixel sequences, completes and shuts down
the link and publishes HVS descriptors after the device barrier. The native driver performs the sink
write before releasing demand. Both modes linked. Service, timing and interrupt behavior await Pi checks.

## XNU controller registration and HDMI callbacks

The [shared service constructor](../crates/kernel-iokit/src/service.rs) preserves XNU module lock order,
the factory slot, both vtable prefix words and the two 512-byte controller allocations. The startup caller
checks the selected slot indices before passing them to Rust. The NVRAM and RTC objects retained 24 and
39 direct XNU imports respectively. Both also use the six registration and logging imports. Keeping the
registration library separate from DMA avoids pulling these dependencies into hosted audio fixtures.

The [NVRAM controller](../crates/driver-nvram/src/controller.rs) checks both chosen properties and copies
a snapshot under the bank lock before invoking the journal. [P065](issues/open/065-nvram-sync-status.md)
remains open. The [RTC controller](../crates/driver-rtc/src/controller.rs) keeps at most eight previous
services alive and logs at most eight failed GETs and eight failed SETs. All 25 checked strings matched
the old ARM64 objects. The [calendar](../crates/driver-rtc/src/calendar.rs) preserves the existing offset
provider check, eight-byte threshold and 80-byte sysctl layouts. Recheck time across boots on the Pi.

The [HDMI driver](../crates/driver-audio/README.md) maps seven windows in order and constructs the
start request from the live port and pinned region. At `d5565395`, invalidation alone could not exclude
a reader already past the generation check. The Rust port therefore accesses each of the nine masks
atomically on both paths. This preserves the wire layout and generation ordering. A coherent snapshot
during overlap remains unproven. The [shared mutex](../crates/kernel-iokit/src/lifetime_mutex.rs)
discards a losing allocation. [Callback publication](../crates/driver-audio/src/ffi/callback.rs) stores
the context before releasing the handler. The remaining IOAudioFamily calls need hardware review.

## Reporters, block I/O and HDMI DMA

The [GPU reporter](../crates/driver-gpu/src/report.rs) keeps 49 registry strings in order, collects six
live mailbox readings and samples display counters directly. The fan thread owns reporter state after
registration. The accelerator retains dirty clients under its lock. Rust releases them after publishing.
The [CPU provider](../crates/driver-power/src/cpu_report.rs) clones the actual vtable with two prefix
words and receives the release-specific slot count and method indices from the platform. It restores the
original vptr on failure. The synthetic count of 272 and slots 137 and 138 are build inputs only. The 20
direct XNU function imports match the removed provider.

The [USB block adapter](../crates/driver-storage/src/apple_block.rs) keeps all 15 XNU imports, the
32-byte disk reference, single startup probe, generation and liveness checks, 16-parent lookup and
512/4096-byte block limits. Its 256 KiB transfers use 4096-byte alignment. It pairs prepare with complete
and copies read data to the caller only after a full transfer. Both Darwin journal fixtures linked.

The [HDMI poll](../crates/driver-audio/src/ffi/link.rs) distinguishes an absent sink, a changed generation
and an invalid DMA position. The watchdog retains its timestamp and wrap rules. The gain and mute words
use relaxed atomic access. Format publication reloads the nine-byte snapshot after each native call.
[DMA setup](../crates/driver-audio/src/link/dma.rs) pins 393,248 bytes aligned to 16 KiB, releases on
description failure and orders the descriptor barrier before configuration. Check the live handoff,
publication timing and interrupt ownership on the Pi.

## RP1 cooling, platform waits and audio sessions

The [fan worker](../crates/driver-sensors/src/fan_driver.rs) retains the order of five mappings, full
cooling before PWM, 4,000 GPIO samples, initial poll before launch and rollback on worker failure. The 12
direct XNU imports match the former driver object. The shared [mailbox](../crates/platform-mailbox-channel/src/lib.rs)
handles AVS and firmware temperature. Rust snapshots only the fields used after unlock. Building in place
removed a compiler copy that used XNU's reserved `w18`. Both synthetic objects passed the unchanged checks.

The [poller](../crates/kernel-iokit/src/mmio.rs) reads before testing its wrapping deadline. PCIe MDIO
waits up to 1,000 µs and Ethernet TX waits up to 2,000 µs with the same 10 µs interval. Audio session
cases cover 56 configurations in both diagnostic modes, 1,680 interruption points and 112 complete
snapshots. The 43 log strings and nine native argument signatures were compared at build time.
Review the nine-byte rate snapshot during hot-plug before hardware sign-off. The primary display serializes
EDID writers, but an audio reader can check the generation before loading the rates. The [atomic byte accesses](#xnu-controller-registration-and-hdmi-callbacks)
at `d5565395` address the data race. A mixed snapshot remains possible.

## ACT, Ethernet and mapped HDMI samples

The [worker](../crates/driver-power/src/led_ffi.rs) keeps the 500 ms timer and samples `vm.loadavg` once
per heartbeat period. Its 24-byte LP64 record has the signed scale at offset 16. A failed or short sample
still sets the scale to zero. The boot owner publishes the two levels after setting up the lock and mapping.
[SD transfers](../crates/driver-sdhci/src/ffi/retry.rs) acquire the shared byte directly. Both driver
builds retained STLRB and LDARB. The [mapping adapter](../drivers/storage/sdhci/sdhci_bcm2712.cpp)
keeps the ACT window distinct from the SD rails while sharing their lock. The four direct XNU imports
were present in the previous ACT object. The native startup and disk fixtures still link.

The [Ethernet cases](../crates/driver-ethernet/src/ffi/ioctl/tests.rs) retain the unaligned record,
five command layouts, capacities −1 through 6, copyout fault precedence, MTUs −1 through 1,501 and all
16 flag combinations. Both Darwin SDK architectures accepted the generated assertions. Only the native
adapter sees the live interface. The media list stays in Rust until the XNU copyout call.

The [HDMI cases](../crates/driver-audio/src/link/tests.rs) include 1,344 cleanup rows, 504 changed words,
112 replacements and 280 timeout and retry rows. The [mapped probe](../crates/driver-audio/src/ffi/mapped.rs)
uses the same volatile writer as playback for 84 stereo and 108 surround samples. The frame loops
preserve PCM, gain and ring store order and the completion barrier even for an empty range.
The static generation word replaced a callback. Both driver modes kept 40 acquire-load sites.

## GPU classes, mapping and HDMI transport

The [method table](../crates/kernel-iokit/src/table.rs) preserves both Itanium prefix words. The kernel
constructor still receives cleared 64-byte storage before the override at slot 21 of 30. A variable-length
copy in `f947adb6` pulled in a toolchain routine that used reserved register w18. Word stores in `5a21a21e`
kept the register check intact. [SDHCI](../crates/driver-sdhci/src/ffi/bus.rs) now shares the mapping
with IOKit. Host Control 1 at 0x28 stays 32-bit, Host Control 2 at 0x3e stays 16-bit. Failed replacements
leave the old mapping live. The card and tuner records shrank to 104 and 40 bytes.

The [GPU boundary](../crates/driver-gpu/src/ffi/service.rs) calls XNU directly, installs the task only
after superclass initialization and registers usage under the existing lock. A failed open preserves the
reply and releases a constructed client once. The [native owner](../drivers/gpu/v3d_service.cpp) installs
classes between the one-time claim and release store. The poller reads the completed instance with acquire
ordering. The native layout assertions cover TFU, CSD, display ranges and return codes.

The [packet cases](../crates/driver-audio/src/link/tests/packet.rs) preserve 3,360 retry and failure
iterations. The [event matrix](../crates/driver-audio/src/link/tests/events.rs) covers all occurrences of
six cancellation events across 56 configurations. The ring sweep drives 28 PCM and 36 surround configurations
through setup and shutdown. DMA channel 10 acknowledges bit 2 before the timestamp callback. The display lock
does not exclude that interrupt. The shared [MMIO store](../crates/kernel-iokit/src/mmio.rs) retains DMB ST
and DSB SY. Check concurrent stop and acknowledgement on the Pi during the final pass.

## Block services and audio

The [NVMe table](../crates/driver-nvme/src/ffi/media.rs) takes its live controller from the native
owner and sends synchronization directly to the Rust queue. The two hardware cache overrides follow
the shared installation. The fixture uses Rust function pointers with checked types. A first build at
`4f66e20c` linked `unwrap_failed`. The [installed service](../crates/driver-nvme/src/ffi/media.rs)
at `843bd325` uses the controller source published before its methods. Both final links exclude the
panic path. The import and register checks are unchanged.

At `b785e3d1` both linked [SD ejection methods](../crates/driver-sdhci/src/ffi/media.rs) retained the
lock call, two generation loads, both release stores and power off before unlock. The native owner
updates registry properties after unlocking. The inactive instance cannot eject a replacement card.
Identity strings remain at byte offset `0x1b6` and the generation stays at `0x1f0`.

The [HDMI packet path](../crates/driver-audio/src/link/packet.rs) keeps the 100-sample wait and
verifies register values before updating ownership. The [DMA path](../crates/driver-audio/src/link/dma.rs)
retains the descriptor offset, two shutdown reads and bounded reset wait. One freestanding code generation
unit avoids a compiler copy using XNU's reserved x18. The native IRQ handler and logging remain.
The [session](../crates/driver-audio/src/link/session.rs) keeps the gate and generation checks through
teardown. Its initial port kept 184 assertions in the native fixture.

## Registration and device access

At `30146a4f` the [registration port](../crates/kernel-iokit/src/registration.rs) used the same six XNU
imports as `kernel/runtime/iokit.cpp` at `96b915a6`. The [linker](../kernel/interfaces/build.py) verifies the
exact set for this object and requires all other selected Rust objects to be self-contained. The ARM64
logger kept its 17 instructions. Pre-load acquires the optional recursive lock before raw registration and
releases on failure. Post-load samples the lock after the raw call and preserves its return code.

The [HEVC bus](../crates/driver-hevc/src/bus.rs) retains a single 16 KiB mapping, 21 log identifiers,
the second store barrier before the 50 µs poll and cache invalidation in 64-byte steps. The
[USB walk](../crates/driver-usb/src/dma.rs) retains its 16 GiB aperture, 16 KiB splits and
[Project Malum credit](apple-usb.md#source-and-credit). The [RP1 fan](../crates/driver-sensors/src/fan/rp1.rs)
keeps the full-cooling sequence, GPIO45 bit, 2 ms probe, 4,000 tachometer samples and duty publication.
The [audio ring](../crates/driver-audio/src/transport.rs) at `b6ad2590` keeps relaxed byte accesses,
volatile sample words and the final barrier. Its [cases](../crates/driver-audio/src/link/tests/ring.rs)
retain all 65,536 sample values for seven rates on both ports and revisions and 36 surround layouts.

At `0022adac` the [NVMe host buffer](../crates/driver-nvme/src/ffi/host_memory.rs) began using the same
Rust DMA operations as IOKit. At `10c7539f` ordinary and polled NVMe and mapped SD requests began using
[shared segment dispatch](../crates/kernel-iokit/src/segment.rs). Both driver objects load byte offset
`0x158` and pass `0x800`. The native slot assertions check 43 against the generated 26B131 bindings.
Raw SD supplies no descriptor. The NVMe buffer record shrank from 88 to 80 bytes. Both synthetic links
passed and the three previous NVMe DMA callback returns disappeared. See the
[remaining callback paths](rust-ffi.md#current-interfaces). All hardware checks remain pending.

## Card, queue and address mapping

The [bus cases](../crates/driver-sdhci/src/bus/tests.rs) and [NVMe requests](../crates/driver-nvme/src/ffi/smart.rs)
replace the native workloads through `9fbac7e7`. The six-archive boot harness retains its PIO probe.
The GPU [page writer](../crates/driver-gpu/src/memory.rs) covers 4,096 split cases and descending rollback.
The [submission code](../crates/driver-gpu/src/submission.rs) resolves a snapshot after the native owner check.
The address index uses 16-bit entries per 64 KiB. At `77bd9176` Rust owns the pending flag exchange and retry.
Both diagnostics modes preserved the `swpalb` exchange and all three `dsb sy` publication barriers.
At `9d15ab38` the two diagnostic links selected 26 GPU imports. The recovery policy still short-circuits a
failed reset. Rust returns separate release and retention counts. The native lock protects destruction.
The [locking review](../crates/driver-gpu/README.md) remains open for mapping publication and TFU lookup.

## Software frames, notifications and boot matching

The [frame port](../crates/driver-display/src/scanout/frame.rs) preserves record length and routed format
guards, the first accepted plane, clipping, sampling, pair and tail widths, odd clears and boot centering.
The [comparison](../crates/driver-display/src/scanout/tests/frame.rs) checks five pitched copies and short
input rejection. [Notification state](../crates/driver-display/src/hotplug/notify.rs) now owns 16 clients
and 12 rights per client. The driver retains the lock across XNU reference creation and drops released
rights after unlocking. Both HDMI fixtures still compile the EDID, monitor and mapped-copy layouts.
Selected display imports changed from 109 to 105 and then 107. Joined text changed by +404 and then −452
bytes. KMS objects and unresolved dependencies were identical.

The [identity port](../crates/kernel-runtime/src/vmm_identity.rs) retains the exact process matches, a
32-byte zeroed name, release and acquire on the Bluetooth flag and the four-byte firmware default.
The native shim passes three Darwin functions. Both runtime links gained one import and lost 36 text bytes.
At `4c522761` synthetic driver RX sizes were 535,728 and 535,888 bytes, RO sizes 74,168 and 74,184 and
writable sizes 24,845 and 24,853. Eight ARM64 Darwin driver executables had no undefined symbols.

The subsequent [boot port](../crates/driver-storage/src/boot.rs) preserves the 171-byte matching XML,
firmware range validation and audio DREQ selection. The selected links gained four imports and 147 text
bytes. The native driver still performs uncached word loads and the read barrier before releasing both
objects. Six archives linked with the original IOKit boot fixture. No driver or fixture ran.

## Cursor, tint and presentation

At `2b661174` the [tint wait](../crates/driver-display/src/scanout.rs) retained pending swap suppression,
the 10 ms grace period and four-millisecond abortable waits. No shared state borrow crosses a sleep.
At `0016faa2` Rust took over pitched cursor reads, the private shadow, volatile uploads and the exact
wire lengths and reply rules for Night Shift, contrast and filter input. Reading individual coefficients
avoided a compiler-generated copy that used the kernel's reserved register `x18`. Both diagnostic builds
retained the same display-list commit sequence, including 32-bit cursor stores and `DSB SY`.

At `098e3756` the two synthetic links used 536,388 and 536,548 executable bytes, 74,152 and 74,168
read-only bytes and 24,849 and 24,857 writable bytes. Both selected 459 Rust names. At `bffb5666`
[display history](../crates/driver-display/src/scanout/stats.rs) separated the relaxed counters from
damage flags owned by the presentation lock. The comparison covers seven copy outcomes, 200 untouched
redraws, latch counts and timing. Both display links selected 109 imports and the KMS objects were
unchanged. Code shrank by 564 bytes. No display behavior was exercised.

## Interrupt routing and scanout

At `a53dcd85` the [RP1 router](../crates/platform-rp1/src/msi.rs) restores the selection registers before
publishing a route. It remasks and disables a failed readback. The native code owns the lock, mappings and
hypervisor call. The five consumer objects were unchanged. The linked code fell by 80 bytes and BSS grew by four.

At `e5c011b2` the [HEVC interrupt handler](../crates/driver-hevc/src/interrupt.rs) preserves all 21 reason
IDs, startup reads, status acknowledgement, entropy phases, barriers and pending state under the lock.
The native caller wakes the waiting thread after observing that state. Code and constants grew by 112 bytes
and BSS grew by seven. At `11c64203` Rust took ownership of contiguous scanout preparation, segment queries,
zeroing, publication and cleanup. The Rust comparison covers the same six rollback traces, four sizes and four
mode ranges. Both display links selected 107 names. Code grew by 176 bytes with unchanged data and BSS.

At `c908691f` both synthetic drivers combined 44 native units and 26 Rust archives. In configuration order
they used 534,948 and 535,108 executable bytes, 74,112 and 74,128 read-only bytes and 24,849 and 24,857
writable bytes. Eight ARM64 Darwin driver programs linked with no undefined symbols. At `3a0fe65a` the
[console handoff](../crates/driver-display/src/scanout.rs) retained the platform sequence `5/null`,
`2/PE_Video`, `4/null` with release on the successful transition. Both display links selected 108 names.
Code grew by eight bytes with unchanged data and BSS. No driver ran.

## Shared bank and storage reports

At `4835dde0` the [always-on bank](../crates/platform-bcm2712/src/aon.rs) replaced `aon_gpio.cpp`.
The power and SD drivers link the same Rust implementation and share a single native lock slot.
Disassembly retains the 32-bit reads and writes with `dmb ld`, `dmb st` and `dsb sy`, separate updates
for data and direction, the `0x18` rail mask and both 25,000 µs delays. The ACT mapping path calls Rust
page planning before entering the native mapping function. The Rust bank library exports no C symbols.

At `1b6cf4f9` the [NVMe report path](../crates/driver-nvme/src/ffi/reports.rs) moved identify and health
sampling to the Rust admin queue. The two identify transfers still use 4,096 bytes each and SMART uses 512.
The driver now imports 18 Rust entries. The two diagnostic configurations retain the same selected names.

At `f399247a` both synthetic configurations linked 46 native driver units. RX occupied 534,948 and 535,108
bytes, RO occupied 74,024 and 74,040 and RW occupied 24,849 and 24,857. The eight ARM64 Darwin links covered
boot device, platform, Ethernet, GPU, GPU service, NVMe, startup and add-on startup. All used synthetic
bindings where required. Hardware verification and the private kernelcache build are pending.

## Ethernet ownership and camera transfers

At `d1d7cff2` the [DMA operations](../crates/driver-ethernet/src/ffi/descriptor.rs) use individual volatile
words. Both ARM64 configurations preserved the RX status, high and reserved writes, store barrier, low
address and second barrier. TX writes the status last and commits behind a store barrier. The direct
[fixture](../crates/driver-ethernet/src/ffi/descriptor/tests.rs) keeps both snapshots for 512 receive slots,
the wrapped submissions and eight-slot release order. The native probe still checks the Darwin SDK.

At `542aa2db` five sensor records, two modes and 12 strings matched the previous ARM64 bytes in both modes.
GPIO and UVC objects stayed identical. Removing the old DesignWare header retained offsets `0x30` and `0x34`.
At `594a223f` the [Rust camera workload](../crates/driver-camera/src/ffi/tests.rs) took over rejected RAW10
widths, YUY2 statistics and EP0 requests. The bridge object and conversion, control and initialization code
matched in both modes. Native packed record assertions remain in the actual bridge.

At `9a339f87` both synthetic links selected 453 of 498 names with 645 branch sites and executable sizes
of 534,340 and 534,500 bytes. Eight ARM64 Darwin fixture executables linked, including Ethernet and startup.
Native Wi-Fi and final kernel images still require the private kernelcache.

## Board startup and pin operations

At `1c288223` Rust took over the page planner checks, five startup cases and both add-on slots.
Twelve ARM64 Darwin fixtures linked. The selected driver objects and joined links matched in both modes.
At `0666e381` the twelve audio slots, MAI thresholds and DMA channel masks moved to Rust. The HDMI audio
link retained 29 imports. At `34b513bf` and `8e46d352` the last Wi-Fi board, calibration and firmware tree
copies were removed. Storage no longer imports Wi-Fi. PCIe and RTC use one typed settings read. The calibration
workload still needs private inputs.

At `181c0545` the [pin operations](../crates/driver-gpio/src/pins.rs) and [register checks](../crates/driver-gpio/src/tests.rs)
use the same Rust methods. Live operations lend three regions and synchronous read and write callbacks under
the original locks. ARM64 assembly preserves the conditional status read, fresh sample, pad gating, alias
writes, six restore writes and edge clear before notification. The MMIO accessors retain the load barrier,
store barrier and completion barrier. Both synthetic drivers linked, with 535,076 and 535,236 executable bytes.

## HDMI and scanout comparisons

At `5466c56a` and `e917dd99` the [Rust KMS cases](../crates/driver-display/src/tests/kms.rs) took over clock,
timing, SCDC, color depth and HVS checks. The last `PECTIN_RUST_DISPLAY` guards and 22 KMS headers are gone.
The [native fixture](https://github.com/nikhil-pandey/pectin/blob/873a302e276faf3eb7f3113f8415e2f6d4eadbe4/tests/drivers/hdmi_kms_notify_test.cpp) still records register writes, failures, locks
and waits. Both ARM64 GCC and Clang linked its regular and injected sanitizer builds.

Against `5466c56a`, display, KMS, GPU, HDMI audio, audio IOKit and mailbox objects, the 111-symbol Rust display
object and the combined relocatable link matched byte for byte in both diagnostics modes. At `3df2a8e0` both
synthetic driver links selected 452 Rust functions and one data symbol with 646 branch sites. Executable
sizes stayed at 534,692 and 534,852 bytes. Native Wi-Fi still needs the private kernelcache.

## Controller and hot-plug checks

At `938813d3` [Rust](../crates/platform-rp1/src/msi.rs) took over NVMe's firmware BAR7 check.
Only the MIP1 caller checks the firmware window when strict programming fails. Keep both reads at offset
`0x4124`, first comparing the page with `0x131000`, then checking the enable bit. The RP1 caller still
requires successful programming. Both synthetic driver builds preserved the MMIO order and read barriers.

At `11621787` the [monitor workloads](../crates/driver-display/src/tests/hotplug.rs) replaced the alternate
C++ hot-plug target, monitor state machine and firmware descriptor selection. The [native cases](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/drivers/hotplug_host_test.cpp)
still check boot pixels, descriptors, swap rectangles, EDID pointers, notification rights, mode output and a
two-port probe through the ABI. The display driver object matched byte for byte with both EL2 configurations.

The two synthetic links occupied 534,692 and 534,852 executable bytes, 73,896 and 73,912 read-only bytes,
and 24,849 and 24,857 writable bytes. Each still used 453 symbols and 646 branches. Eight ARM64 Darwin
executables for GPU host and service, platform, NVMe, Ethernet, boot device and both startup configurations
linked against generated KPI slots without undefined symbols. The existing `reserve-x18` compiler warning
remained. Static checks of the display code found no prohibited register use. The native Wi-Fi and final
kernel links still need the private 26B131 image.

## CPU and driver workloads through 7fe014b1

The `3f5d1430` follow-up moves PCIe link speed and DMA boundary cases into [Rust](../crates/platform-pcie/src/tests.rs).
Pin revision and timeout checks moved to Rust at `44da3cb0`. The [lock fixture](https://github.com/nikhil-pandey/pectin/blob/873a302e276faf3eb7f3113f8415e2f6d4eadbe4/tests/drivers/hdmi_kms_notify_test.cpp) still exercises the native guard.

The [complex instruction probe](../crates/kernel-el1/src/mac_test/probe.rs) checks the interrupted PC and the
probing thread's snapshot in X10. A reserved instruction resumes at the adjacent RET. Darwin signal return
restores the mask. The caller restores FPCR, FPSR and the previous action. Inspection covered all 248 pairs.
[Rosetta](../crates/rosetta-hook/src/probe/native.rs) keeps separate [Darwin](../crates/rosetta-hook/src/probe/darwin.rs)
and [Linux](../crates/rosetta-hook/src/probe/linux.rs) contexts and calls the emulator directly.
The context offsets matched the platform headers. Production EL1 and Rosetta objects and both hosts' assembly
runners matched the preceding builds. Live exceptions and instruction results remain open.

NVMe, SDIO and GPU production assembly matched the preceding builds. [NVMe](../crates/driver-nvme/src/tests/controller.rs)
covers the controller lifecycle. [SDIO](../crates/driver-wifi/src/tests/sdio.rs) takes command encoding, clock
selection, card tuples, DDR50 and backplane addresses. The [link fixture](https://github.com/nikhil-pandey/pectin/blob/6a2d43a1a26dba5c63c581599440b931d5d2cbc5/tests/wifi/test_wifi_sdio_link.cpp)
retains the six simulated register sequences. [GPU allocation](../crates/driver-gpu/src/tests/allocation.rs)
and [diagnostics](../crates/driver-gpu/src/tests/diagnostics.rs) cover the portable decisions. The native
GPU probes keep pointer reuse, service publication and IOKit construction. They require Clang's KPI builtins.
The eight Darwin driver links used the release profile's synthetic slot numbers and two-level resolution.

## Stage 1 and driver workloads through df9f083f

[Stage 1](../crates/platform-rp1/src/stage1.rs) at `77c7f53b` closes the early boot dependency on the RP1
comparison headers removed at `cc7d1f28`. The driver and shim reuse the same endpoint implementation.
The [firmware USB reader](../crates/platform-firmware/src/usb.rs)
supplies the shared DWC3 tuning. Six tree variants, MSI-X rollback and 256 inbound window traces moved to Rust.
The ARM64 helper link with branch stubs uses 4,944 bytes. Inspection found no undefined symbols, reachable
panic calls or X18 use in those helpers. The [three larger Stage 1 links](rust-migration.md#stage-1-and-native-workloads)
also include assembly and splash data.

The [H4 workload](../crates/driver-bluetooth/src/tests.rs) keeps partial replies, cancellations and completions.
Five IOSerialFamily probes retain the native port interface. Ethernet, CSI and USB camera assembly matched
the previous production builds. The SD bus workloads retain 256 capability combinations, command, capacity
and frequency sweeps. The optimized Rust host frame for `start::pass` changed from 480 to 464 bytes after
extracting the control value. The generated driver assembly remained unchanged. Temperature, camera, link,
transfer and card behavior all need the final board pass.

[Device memory](../crates/kernel-el1/src/qemu/device_memory.rs) uses volatile byte copies to keep the
compiler from bringing in a helper that clobbers W18. [EL2 entry](../crates/kernel-el2/src/qemu_entry.rs)
retains the 2 KiB vector table. [Fast path predictions](../crates/kernel-el1/src/qemu/fast_path/reference.rs)
cover 19,998 register cases independently. The [emulation image](../crates/kernel-el1/src/qemu/emulation.rs)
keeps all 30 console messages. Test-only assertion formatting may use X18. Production EL1 stayed byte-identical
against `3eb82d8a` with the same compiler. No guest or host workload ran.

## Mailbox and expansion header

[Fixed property requests](../crates/platform-mailbox-channel/src/property.rs) preserve the eight tag shapes and
response policies from `7c4949aa`. Board revision and the ordinary setters still use transport success.
Display count and ID require an answered four-byte tag. Physical size requires two nonzero words.
The two output pointers can alias, so the driver receives width before height. The EDID caller can supply
a null output and skip the transaction. A failed exchange leaves the destination untouched.

The first [EDID publisher](../crates/platform-mailbox-channel/src/display.rs) and an inlined loop both introduced
a freestanding `memcpy` using w18. At `92d42049` a separate four-byte store preserved byte alignment and
kept x18 free. The [mailbox workloads](../crates/platform-mailbox/src/tests.rs) retain 3,807 EDID length
and fault combinations, 180 display clock replies, the 32 clock IDs and framebuffer publication checks.
The unanswered-tag case has a successful message status. At `32f79cd8` these cases and the rail workload
share [one Rust simulation](../crates/platform-mailbox-channel/src/channel/simulation.rs) with an independent
DMA buffer. Both driver configurations built at `b7ba5dcb`. No firmware replies have been exercised on a Pi.

The [expansion header workload](../tests/drivers/run_header_tests.sh) still builds the native pin and console
checks. The [RP1 firmware workload](../crates/platform-rp1/src/firmware/header/tests.rs) takes the private
Device Trees at execution time, outside Bazel inputs. The [I²C](../crates/driver-i2c/src/tests.rs) and
[SPI](../crates/driver-spi/src/tests.rs) fixtures provide Rust register models. The [serial](../crates/driver-serial/src/tests.rs)
and [GPIO](../crates/driver-gpio/src/tests.rs) cases call Rust queue, admission and permission logic directly.

## Driver ownership through 520eb57e

- The seven [HDMI rate records](../crates/driver-audio/src/format.rs) matched the 42 integer fields in
  Clang’s previous table. Compile-time checks cover the seven dividers and all four link clocks.
  [Packet restoration](../crates/driver-audio/src/loan.rs) holds two nine-word arrays and metadata in
  one 80-byte record. Whole-array copies introduced a freestanding `memcpy` using x18, so the Rust owner
  copies changed words in a bounded loop. The driver initializes the output array before lending it to
  Rust. Both diagnostic builds passed the reserved-register check.
- The [control channel](../crates/platform-mailbox-channel/src/channel/simulation.rs) supplies simulated
  PMIC replies to the [power tests](../crates/driver-power/src/tests.rs). The [LED discovery cases](../crates/driver-power/src/led/tests.rs)
  and [HEVC identity cases](../crates/driver-hevc/src/identity/tests.rs) use local firmware outside Bazel.
  Both startup-disk workloads link the Rust discovery operations. The SDHCI fixture now lends the full
  [scripted card](../crates/driver-sdhci/src/pio_fixture.rs) required by the existing inspector.
- [Block and GPT](../crates/driver-block/) checks include callback spans, the independent checksum and
  exact repair bytes. The native tests keep IOKit descriptor traversal and vtable coverage.
- The [USB bridge](../crates/driver-usb/src/bridge.rs) owns both PCI configuration spaces and their
  immutable write mask. A byte comparison matched 512 initial bytes, 256 mask bytes and the complete
  Stage 1 USB object. The kernel-facing hooks kept their signatures. The [shared offsets](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/usb/apple_usb_bridge.hpp)
  and device mappings remain native. Hardware verification is pending.

## Driver branches after 8b9bac3b

The [26B131 build](../kernel/interfaces/build.py) and the host workloads select no comparison configuration
in these 22 translation units. Removing the unused branches dropped 5,595 lines net. The preprocessed ARM64
code matched before and after in all four combinations of EL2 diagnostics and native Wi-Fi selection, ignoring
blank lines and the source locations reported by `MUST` in `hevc_engine.cpp`. The failure property and log still
use the current line number. This comparison checks source selection only. A full native Wi-Fi build requires
the private kernelcache to generate its registry slots.

| Files at `8b9bac3b` | Rust owners | Remaining native work |
| --- | --- | --- |
| `cam_rp1_csi.cpp`, `cam_uvc_bridge.cpp`, `hevc_engine.cpp`, `hevc_service.cpp` | `driver-camera`, `driver-hevc` | Device ownership, DMA, interrupts and IOKit |
| `display_bcm2712.cpp`, `v3d71_hw.cpp`, `v3d_service.cpp` | `driver-display`, `driver-gpu` | Register programming, synchronization and application buffers |
| `eth_rp1_macb.cpp`, `wifi_cyw43455.cpp`, `wifi_native_boot.cpp`, `wifi_native_join_worker.cpp` | `driver-ethernet`, `driver-wifi` | Network interfaces, firmware and workers |
| `apple_block_raw.cpp`, `nvme_bcm2712.cpp`, `sdhci_bcm2712.cpp`, `apple_usb_dma.cpp` | `driver-block`, `driver-nvme`, `driver-sdhci`, `driver-usb` | Mappings, controller access, request lifetimes and completion |
| `header.cpp`, `pl011.cpp`, `rp1_msi.cpp`, `vc_mailbox.cpp` | Header bus crates, `driver-serial`, `platform-rp1`, mailbox and power crates | Discovery, hardware transactions and interrupts |
| `act_led.cpp`, `fan_rp1.cpp`, `smc_pi5.cpp` | `driver-power`, `driver-sensors` | GPIO, PWM and sensor registration |

The [board identity](../crates/platform-bcm2712/src/identity/tests.rs),
[button](../crates/driver-power/src/button/tests.rs), [fan](../crates/driver-sensors/src/fan/tests.rs),
[volume](../crates/driver-audio/src/volume/tests.rs) and [RTC](../crates/driver-rtc/src/tests.rs)
workloads moved to their owning crates by `7dae6379`. The native drivers still call their production adapters.
The [button argument order](issues/fixed/132-button-mode-order.md) was made explicit at `ca819eae`.

## Driver operations after 0eccb923

The [build record](rust-migration.md#firmware-commands-driver-workers-and-iosurface-textures) covers
both synthetic links. The two native Wi-Fi workers require separate compilation on Linux.

| Native caller | Rust operation | Native work left |
| --- | --- | --- |
| [Mailbox](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) | [Governor startup and clock acknowledgments](../crates/driver-power/src/dvfs.rs), [display replies](../crates/platform-mailbox-channel/src/display.rs), [serial](../crates/kernel-keystore/src/board.rs), [MAC](../crates/platform-mailbox-channel/src/property.rs) | Read boot arguments, map the channel, run the worker, publish properties and report failures |
| [System information](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/platform/bcm2712/sysinfo_pi5.cpp) and [rail sampling](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/crates/driver-power/native/pmic_policy.hpp) | [Board identity](../crates/platform-bcm2712/src/firmware.rs) and [PMIC readings](../crates/driver-power/src/pmic.rs) issue their own [firmware commands](../crates/platform-mailbox-channel/src/channel.rs) | Own mappings, timing diagnostics and registry writes |
| [HDMI audio](../drivers/audio/hdmi_audio_iokit.cpp) | [Stream admission](../crates/driver-audio/src/format.rs), [ring positions, elapsed time and watchdog](../crates/driver-audio/src/transport.rs) | IOKit stream transitions, DMA, timer and clock access |
| [SD host](../drivers/storage/sdhci/sdhci_bcm2712.cpp) | [Stable insert and removal](../crates/driver-sdhci/src/card.rs) with two initialization attempts | Sample detect pins, lock the slot and announce changes |
| [NVMe](../drivers/storage/nvme/nvme_bcm2712.cpp) | [Admin and I/O waits](../crates/driver-nvme/src/queue.rs) check completion before the deadline | Preserve interrupt locking, dequeue, clock reads and waits |
| [Wi-Fi startup](../drivers/wifi/wifi_native_boot.cpp) and [join](https://github.com/nikhil-pandey/pectin/blob/e15c9aa18fd58b4158e490924fdbc2975833e8a3/drivers/wifi/wifi_native_join_worker.cpp) | [Join source, retries, disconnect and wake intervals](../crates/driver-wifi/src/worker.rs), [scan matching and channel selection](../crates/driver-wifi/src/apple.rs) | Firmware requests, packet movement, timers and link notifications |

The SD hotplug adapter calls Rust initialization directly while the slot is locked. NVMe uses one wait
algorithm for admin and data commands. The native comparison objects for both Wi-Fi workers, SD, audio
and NVMe matched their previous builds byte for byte. Full 26B131 integration and Pi verification remain open.

## Driver decisions after 3b4a9627

| Native owner | Rust operation | Native responsibilities retained |
| --- | --- | --- |
| [RP1 header](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/drivers/gpio/header.cpp) | [Inventory](../crates/driver-gpio/src/requests.rs), [I²C reply](../crates/driver-i2c/src/transaction.rs), [SPI limits and reply](../crates/driver-spi/src/ssi.rs) | Firmware target lookup, locks, register access, IRQ waits, GPIO selection and IOKit results |
| [HDMI](../drivers/audio/hdmi_audio_bcm2712.cpp) and [IOAudio](../drivers/audio/hdmi_audio_iokit.cpp) | [Clock readback, LPCM admission, MAI, InfoFrame and DMA routing](../crates/driver-audio/src/stream.rs), [format enumeration](../crates/driver-audio/src/format.rs) and [PCM frames](../crates/driver-audio/src/volume.rs) | DMA ownership, HDMI ordering, ring stores, callback synchronization and macOS format publication |
| [V3D service](../drivers/gpu/v3d_service.cpp) | [Client lifetimes and time accounting](../crates/driver-gpu/src/performance.rs), [queue status and waits](../crates/driver-gpu/src/queue.rs) | Clock reads, client lock, retain and release, IORegistry objects and waits |
| [Display adapter](../crates/driver-display/native/direct.hpp) | [Framebuffer and scanout requests, tint and acquisition replies](../crates/driver-display/src/scanout/direct.rs) | Task references, presentation locks, mapping, failure rollback and method dispatch |
| [HEVC service](../drivers/video/hevc_service.cpp) | [Request shapes, accepted and completed picture state and serial history](../crates/driver-hevc/src/session.rs) | Session lock, descriptor mapping, queue publication, memory barriers, waits and cancellation order |
| [USB DMA](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/usb/apple_usb_dma.cpp) | [Transfer clipping, physical page spans and buffer capacity](../crates/driver-usb/src/dma.rs) | Descriptor calls, physical translation, cache operations and native entry points |

The legacy flip accepts an absent output. An acquisition caps the wait at 200,000 µs and exposes the
handle only if the caller supplied a fifth word. The framebuffer query reports a generation and optionally
the HDR white level. The direct protocol checks up to six input words, including unused positions.
The [driver link checks](rust-ffi.md#current-interfaces) cover both diagnostic configurations. Keep the
[reserved-register warning](issues/open/082-reserved-register.md) open.

## Camera controls after 1d9bf3dc

The [RP1 driver](../drivers/camera/cam_rp1_csi.cpp) passes a controller and clock to the
[sensor operations](../crates/driver-camera/src/sensor.rs). Rust performs the ordered probes, optional
standby, IMX219 mode lookup, layout calculation and control initialization. It distinguishes failed
startup from normal shutdown. The driver retains the port lock, power, clocks, pin multiplexing, MMIO,
barriers, DMA ownership, interrupts and logging. The old sensor dispatch table has no production consumer.
The [comparison](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/drivers/cam_rp1_host_test.cpp) still requests layout separately.

Both archive groups expose 17 camera names. CSI and UVC select 16 together. The native reference object
matched the earlier build byte for byte. The [combined driver results](rust-ffi.md#current-interfaces)
cover both diagnostic settings. Reference board checks remain open.

## What the builds select

| Directory | Files scanned | Selected sites | Comparison sites | Outside the build lists |
| --- | ---: | ---: | ---: | ---: |
| [Audio](../drivers/audio/) | 19 | 148 | 28 | 0 |
| [Bluetooth](https://github.com/nikhil-pandey/pectin/tree/e055d43d2b646c06758216031cec670494fa7287/drivers/bluetooth) | 3 | 41 | 8 | 0 |
| [Camera](../drivers/camera/) | 6 | 118 | 62 | 0 |
| [Display](../drivers/display/) | 75 | 569 | 26 | 0 |
| [Ethernet](../drivers/ethernet/) | 7 | 82 | 12 | 0 |
| [GPIO](../drivers/gpio/) | 7 | 44 | 3 | 0 |
| [GPU](../drivers/gpu/) | 16 | 171 | 23 | 0 |
| [I²C](https://github.com/nikhil-pandey/pectin/tree/b555f4872326705ee79564a9cc9418d7e51db4bb/drivers/i2c) | 2 | 1 | 3 | 0 |
| [NVRAM](https://github.com/nikhil-pandey/pectin/tree/d222ae2891e86ef7a13910bee47f2d0695843040/drivers/nvram) | 2 | 8 | 0 | 0 |
| [Power](https://github.com/nikhil-pandey/pectin/tree/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/power) | 8 | 28 | 33 | 0 |
| [RTC](https://github.com/nikhil-pandey/pectin/tree/d222ae2891e86ef7a13910bee47f2d0695843040/drivers/rtc) | 3 | 19 | 31 | 0 |
| [Sensors](https://github.com/nikhil-pandey/pectin/tree/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/drivers/sensors) | 6 | 36 | 21 | 0 |
| [Serial](https://github.com/nikhil-pandey/pectin/tree/9c0f78a468312015225a284bb85b750f0f8e721e/drivers/serial) | 4 | 37 | 6 | 0 |
| [SPI](https://github.com/nikhil-pandey/pectin/tree/d3a24cc5613bc547845a15ab4863f06f45ec79c8/drivers/spi) | 1 | 0 | 3 | 0 |
| [Storage, top level](../drivers/storage/) | 10 | 68 | 8 | 0 |
| [NVMe](../drivers/storage/nvme/) | 8 | 88 | 44 | 0 |
| [SDHCI](../drivers/storage/sdhci/) | 6 | 96 | 23 | 0 |
| [USB](https://github.com/nikhil-pandey/pectin/tree/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/usb) | 5 | 29 | 6 | 0 |
| [HEVC](../drivers/video/) | 16 | 71 | 12 | 0 |
| [Wi-Fi](../drivers/wifi/) | 41 | 311 | 81 | 1 |
| [Kernel runtime](../kernel/runtime/) | 15 | 118 | 12 | 5 |
| [Shim](../kernel/shim/) | 6 | 7 | 27 | 0 |
| [CPU translation](../kernel/translation/) | 17 | 36 | 46 | 0 |
| [BCM2712](../platform/bcm2712/) | 34 | 220 | 36 | 0 |
| **Total** | **317** | **2,346** | **554** | **6** |

The 218 files with selected bodies include 45 that also supply separate comparison bodies. Another 55 files
provide comparison bodies only. Two files fall outside the source lists and 42 have no counted body. A single
definition containing a conditional branch counts once. For example, production `parse_bootargs` calls Rust and
its C++ comparison lives inside the same function in [boot_device.cpp](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/drivers/storage/boot_device.cpp).
The 554 comparison sites count *additional definitions*, including the nine C source files in these directories.
The classification applies to these builds. Check other consumers before dropping a dependency on a shared header.

## First ports with host coverage

Each row records the original proposal at `78de17a`, the existing owner and the native operation that must keep its current
ordering or lifetime. The linked tests are workloads to rerun with the changed caller. They were inspected for
this audit. No test result or hardware milestone is implied.

| Rust owner and source | Function-level change | Existing check and boundary |
| --- | --- | --- |
| `driver-bluetooth` and `driver-wifi` · [radio_boot_data.hpp](https://github.com/nikhil-pandey/pectin/blob/a5d53521405a3f4f5d28b64721807b3ec88dda46/platform/bcm2712/radio_boot_data.hpp) | Move `valid_bluetooth_hcd_descriptor` and byte extraction in `copy_bytes` and `firmware_crc32` with their shared reader. Preserve the exact descriptor length, reserved word and partial final word. | [SDIO fixtures](https://github.com/nikhil-pandey/pectin/blob/a5d53521405a3f4f5d28b64721807b3ec88dda46/tests/wifi/test_wifi_sdio.cpp) exercise both radios. Keep the aligned word loads in [`map_hcd`](https://github.com/nikhil-pandey/pectin/blob/e055d43d2b646c06758216031cec670494fa7287/drivers/bluetooth/bluetooth_cyw43455.cpp) and [`boot_bytes`](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/drivers/wifi/cyw43455_firmware.cpp). Never expose a device mapping as an ordinary slice. |
| `driver-serial` · [queue.hpp](https://github.com/nikhil-pandey/pectin/blob/d3a24cc5613bc547845a15ab4863f06f45ec79c8/drivers/serial/queue.hpp) and [pl011.cpp](https://github.com/nikhil-pandey/pectin/blob/9c0f78a468312015225a284bb85b750f0f8e721e/drivers/serial/pl011.cpp) | Move `Queue::clear`, `push`, `pop`, `Port::receive` and `transmitting` as a unit with the existing Rust event and watermark decisions. Preserve 16-bit samples, byte returns, wrap and XON/XOFF. | [Header workload](https://github.com/nikhil-pandey/pectin/blob/d3a24cc5613bc547845a15ab4863f06f45ec79c8/tests/drivers/header_test.cpp) exercises the queue. Keep the simple lock, interrupt masking and FIFO reads and writes in `pump`. Check flow control and interrupt-driven loopback on the Pi. |
| `driver-wifi` · [wifi_native_skywalk.hpp](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/wifi/wifi_native_skywalk.hpp) | Move the index changes in `PacketRing::push`, `front`, `pop` and the category selection in `PacketRings::waiting`, `next`. Preserve the empty slot and priority of unblocked traffic. | [Skywalk workload](https://github.com/nikhil-pandey/pectin/blob/e055d43d2b646c06758216031cec670494fa7287/tests/wifi/test_wifi_native_skywalk.cpp) covers full queues, blocking and retry. Keep packet pointers, ownership transfer and completion in [Skywalk](https://github.com/nikhil-pandey/pectin/blob/e055d43d2b646c06758216031cec670494fa7287/drivers/wifi/wifi_native_skywalk.cpp) and [`service_tx_ring`](../drivers/wifi/wifi_native_boot.cpp). |
| `driver-storage` · [boot_device.cpp](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/drivers/storage/boot_device.cpp) | Follow the Rust tree walk through its callbacks. Move field decoding in `take_prop`, `take_hdmi_prop`, `take_dma40_prop`, `take_target_prop` and duplicate handling in `finish_target`. Preserve missing properties, byte order, compatible strings and duplicate suppression. | [Boot device](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/crates/driver-sdhci/src/bootdev_host/driver.rs) and [header trees](https://github.com/nikhil-pandey/pectin/blob/d3a24cc5613bc547845a15ab4863f06f45ec79c8/tests/drivers/header_tree_test.cpp) supply the inputs. Keep the mapping and list allocation native. Borrowed property bytes expire with the tree. |
| `kernel-keystore` · [nvstore_ean.cpp](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/kernel/runtime/nvstore_ean.cpp) | Extend the existing journal plans with the read length and padding in `ean_read_locked`, key reassignment in `ean_swap_locked` and slot removal in `ean_erase_locked`. Preserve the distinct missing-key results and the two output forms. | The [journal workload](../crates/kernel-keystore/src/nvstore_host.rs) exercises reads and swaps but stubs descriptor I/O. Keep `commit_locked`, copies, write ordering and freeing the old image under the current owner. Publish the new set only after a successful commit. |

## Next ports by subsystem

These functions mix decisions with side effects, lack a direct host case, or depend on a second consumer. Start
with a trace of the existing caller. Pass snapshots or bounded buffers into safe Rust, then apply the result under
the same lock, in the same order. The names below identify the parts worth extracting, including mixed callers.
The table already counts these functions.

### Firmware, power and expansion

- **UART.** Since `e9b4180` the [PL011 pump](../crates/driver-serial/src/pump.rs) services at most
  64 receive samples and 16 transmit bytes. The native caller holds the port lock and checks activity
  before lending both queues. At `1df7a85a` the [port](../crates/driver-serial/src/port.rs) also programs line
  settings and handles state, partial transfers and drain delays. Native code enrolls the waiter under
  the lock after the Rust borrow ends. Retain the [publication check](issues/open/124-serial-startup.md) for
  the final hardware pass.

- **System information.** [Rust](../crates/platform-bcm2712/src/firmware.rs) now parses the last data field,
  decimal and hex values, register limits and version lines from [sysinfo_pi5.cpp](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/platform/bcm2712/sysinfo_pi5.cpp).
  Collect raw replies for `readmr`, `version` and `bootloader_version` on the reference Pi. A processed
  IORegistry value cannot establish the firmware's original whitespace or line boundaries.
- **Power and cooling.** [Load and residency](../crates/driver-power/src/dvfs.rs) and
  [rail sampling](../crates/driver-power/src/pmic.rs) now run in Rust. [The mailbox owner](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp)
  reads counters, requests clocks and publishes the samples. Check the 14-rail snapshot under load.
  [PollState](../crates/driver-sensors/src/fan.rs) handles invalid temperatures, filtering, immediate duty
  changes and rate limiting. It shares [clock hysteresis](../crates/platform-firmware/src/lib.rs) directly with
  the mailbox. [Startup and reporting](../crates/driver-sensors/README.md) now plan the five RP1 mappings,
  select full cooling on probe failure and compute the registry values from a locked snapshot.
  The [SMC directory](../crates/driver-sensors/src/smc.rs) holds 13 keys. HID rejects missing live
  readings. AppleSMC keeps the zero-initialized NVMe value on a failed read. Check both interfaces.
  [The driver](../crates/driver-sensors/src/fan_driver.rs) serializes updates, reads the tachometer and
  writes PWM. On hardware compare clock changes, temperature, RPM and manual control together, including a
  missing tachometer. [Direct governor cases](../crates/driver-power/src/tests.rs) complement the native fixtures.
- **GPIO and buses.** [Rust](../crates/driver-gpio/src/events.rs) counts rising and falling edges with saturation
  and decides readiness and reply flags. [`gpioInterrupt`](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/drivers/gpio/edges.hpp) and
  [`collect`](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/drivers/gpio/header.cpp) still own clearing, interrupt acknowledgement, record storage,
  wait registration and wakeups under the existing locks. Check competing edges and timeout on a wired loopback.
  [I²C header transfers](../crates/driver-i2c/src/transaction.rs) call `timing::compute` directly in Rust.
  The [callback record](https://github.com/nikhil-pandey/pectin/blob/e41c679f664c777546f410b1e15c24f3cb9585fd/crates/driver-i2c/native/transaction.hpp) shrank from 48 to 40 bytes. The
  [camera](../crates/driver-camera/native/rp1.hpp) now receives the controller clock and calls
  [the same Rust library](../crates/driver-i2c-timing/README.md) during initialization and recovery.
  Both optimized and native sanitizer runs matched 4,786 transfers and 3,332,165 ordered events. The legacy
  [I²C transfer](https://github.com/nikhil-pandey/pectin/blob/d3a24cc5613bc547845a15ab4863f06f45ec79c8/drivers/i2c/transaction.hpp) and [SPI exchange](https://github.com/nikhil-pandey/pectin/blob/d3a24cc5613bc547845a15ab4863f06f45ec79c8/drivers/spi/ssi.hpp) are comparisons.
  The bus interrupt handlers in `header.cpp` remain live even though no definition in `drivers/spi/` is selected.
- **RTC.** [Rust](../crates/driver-rtc/src/mailbox.rs) builds and validates the eight-word mailbox frame.
  [Clock updates](../crates/driver-rtc/src/clock.rs) record a write only after the firmware acknowledges it,
  allowing an immediate retry on failure. [The transport](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) still moves
  words through the locked DMA buffer and logs failures. [The driver](https://github.com/nikhil-pandey/pectin/blob/d222ae2891e86ef7a13910bee47f2d0695843040/drivers/rtc/rtc_bcm2712.cpp) owns
  the clock lock, IORTC registration and result translation. The [host fixture](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/drivers/rtc_rust.hpp)
  replays 14 frames and maps two nulls to transport failures. The C++ reference still passes null pointers
  to its parser. [Rust tests](../crates/driver-rtc/src/tests.rs) check absent GET and SET frames directly.
  At `2425270`, the [simulated register bank](../crates/driver-rtc/src/tests/firmware.rs) began
  implementing the same Rust transport directly. Check persistence and alarm behavior on the Pi.
  At `98c9293`, [calendar startup and writes](../crates/driver-rtc/src/clock.rs) combined nine helper
  exports into three operations. Native callers hold the clock lock through publication and start storage.
  At `c5ff5ef`, the [RTC sender](../crates/driver-rtc/src/mailbox.rs) and display began sharing
  the [Rust channel](../crates/platform-mailbox-channel/README.md). It checks decoder ownership
  under the native lock, drains late replies and handles firmware errors. Display selection borrows
  the existing lock for the whole transaction. The native boundary owns MMIO, DMA, waits and barriers.
- **ACT LED.** At `572f1ee`, [startup and blinking](../crates/driver-power/src/led.rs) moved to Rust.
  The [SD callback](https://github.com/nikhil-pandey/pectin/blob/18b1e532f91c0fc2e38042fb37770782132b15b3/drivers/power/act_led.cpp) uses two precomputed GPIO levels. The native driver
  retains the release and acquire operations, thread creation, load sampling, sleep and register access.
- **Power button.** At `0d3b850`, the [driver](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/power/pwrbtn_bcm2712.cpp) began calling
  [one poll operation](../crates/driver-power/src/button.rs) for arming, debounce, counters and HID
  reporting. The native work loop publishes a separate atomic snapshot for concurrent event queries.
  Keep interrupt acknowledgement, timer scheduling and HID dispatch on the IOKit side.
- **RP1 interrupts.** At `a49035a`, [MSI-X setup](../crates/platform-rp1/src/msi.rs) began planning
  three page ranges directly with [kernel-io-pages](../crates/kernel-io-pages/README.md). The live
  [native adapter](https://github.com/nikhil-pandey/pectin/blob/800585803f207126a06aea142f9aa0c46bccb38a/platform/bcm2712/rp1_msi.cpp) still maps the host first and stops at the first
  failed bank. Check interrupt routing and repeated setup on the reference board.
- **Existing Rust callers.** [`heartbeat_timing`](https://github.com/nikhil-pandey/pectin/blob/18b1e532f91c0fc2e38042fb37770782132b15b3/drivers/power/act_led.cpp),
  [`acknowledged`](../crates/driver-power/src/cpu_report.rs),
  [`poll_tick`](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/power/pwrbtn_bcm2712.cpp), [`uc_externalMethod`](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/drivers/sensors/smc_pi5.cpp),
  and [`read` and `write`](../crates/driver-nvram/src/controller.rs)
  already use Rust policy. Keep timers, HID dispatch, native result translation, sysctl registration,
  locking and bank copies beside the IOKit callers. Review only residual value decisions with their owning port.

### Display and HDMI audio

- **Transmitter sequence.** At `891d052d`, [Rust](../crates/driver-display/src/link/phy.rs) took over
  [PHY startup and shutdown](https://github.com/nikhil-pandey/pectin/blob/8d64de05b2184b63e153554768d0a9f736dae17c/drivers/display/phy_sequence.hpp). Both HDMI connectors use the same
  calibrated lane and PLL tables. The [KMS owner](https://github.com/nikhil-pandey/pectin/blob/4f471a1f5e98ead59c5d0035261435e8eb3f17f2/drivers/display/hdmi_kms_bcm2712.cpp) holds the lock
  and supplies register and timing callbacks. Check the gate order, pulse, failed mapping and reconnect
  on the reference board. The retained C++ validation still checks the original register sequence.
- **Timing records.** At `d9f2aec1` the [mode entry](../crates/driver-display/src/modes/selection.rs)
  writes all 20 words of `IOAVVideoTimingData`, including the horizontal total at index 1 and the scan code
  at index 19. Preserve those positions even where the native field names differ. The scanout fixture uses
  the same operation. The native driver still publishes the records to IOMobileFramebuffer.
- **Boot and runtime modes.** At `98111baf` and `116833df` Rust began sharing detailed timing lookup and
  reduced blanking synthesis between boot and hot-plug. It selects the published mode, rechecks HDR against
  the current receiver and admits the framebuffer size before allocation. The driver keeps the KMS checks,
  locks and modeset. Check both argument orders for selector 23 and investigate the existing
  [white-level read](issues/open/130-hdr-white-access.md) before signing off concurrent requests.
- **Scanout reuse.** At `c7d4d94b` the [reconnect logic](../crates/driver-display/src/modes/reconnect.rs)
  began comparing initialized EDID blocks, checking whether the existing framebuffer can be reused
  and choosing the next timing ID base. The native driver checks the running HVS output on request
  and holds its original lock while publishing. The three firmware scanout assertions remain in the
  [C++ comparison](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/drivers/hotplug_host_test.cpp) and now compile [directly in Rust](../crates/driver-display/src/tests.rs).
- **Reconnecting a display.** At `daa0e309` the [timing search](../crates/driver-display/src/modes/reconnect.rs)
  began returning one candidate at a time to both hot-plug callers. A single output tries the first descriptor
  at the requested boot size, synthesizing a timing only if none matched. A dual output can retry its active
  timing first. The driver retains the display lock, applies the mode and checks whether it may attempt 1080p.
  Check failed attempts on both connectors. Recheck the [identity copy](issues/fixed/129-display-identity-copy.md)
  in freestanding builds whenever the compiler changes.
- **EDID mode lists.** At `85db49b`, [Rust](../crates/driver-display/src/modes/edid.rs) took over assembly of
  the 32-entry timing list, VIC precedence, preferred mode and physical size selection, CVT reduced blanking
  and high refresh rates. Timings with the same resolution merge when their refresh rates differ by less than
  300 mHz. The six original entry points accepted decoded values and borrowed the caller’s storage.
  [Host comparisons](rust-migration.md#host-comparisons-and-retired-dependencies) matched 6,000 simulated
  lists across two ports.
- **Raw EDID and DDC.** [Rust](../crates/driver-display/src/modes/edid/blocks.rs) checks headers and
  checksums and reads the base descriptors, CEA data and later DisplayID extensions. It uses the
  [existing decoder](../crates/driver-display/src/edid.rs) for detailed timings and sink fields. The
  [adapter](../crates/driver-display/native/edid_modes.hpp) checks the 1,028-byte `EdidMode` layout.
  At `58a274d8` [Rust discovery](../crates/driver-display/src/ddc/discovery.rs) owns both reads of a
  128- or 256-byte record and retries under a 500 ms budget. [The mailbox](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp)
  maps controllers and allocates per-port storage before Rust borrows it.
  Each later block is read in four 32-byte transfers. Preserve partial writes to the native cache.
  At `1d7d279c` the same transfer code reads the clock and classifies the probe's eight-byte header.
  Only the first extension sets overscan. For a malformed DisplayID
  timing with a zero total period, checked division yields zero refresh and the timing filter rejects it.
  Verify both physical ports through hot-plug and refresh changes.
- **EDID comparisons.** The C++ and mixed drivers at `dc76fb7` and the revised Rust parser matched
  byte for byte on 16,384 simulated monitor records spanning one to four blocks on both ports, with
  and without native ASan and UBSan. The comparison covered 349,943 timings, including 3,633 full lists,
  plus status, retries, per-port buffers and logs from 16,957 attempts to read additional blocks.
  The [EDID workload](../crates/driver-display/src/tests/edid.rs) now checks raw DisplayID flags and
  descriptor parsing directly. [Scripted DDC](../crates/driver-display/src/tests/ddc.rs) covers register
  traffic and timeouts. The [hotplug workload](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/drivers/hotplug_host_test.cpp) compiles the native
  layout checks.
- **Display properties.** The fixed encoders and EDID checks now belong to the [Rust mailbox](../crates/platform-mailbox/).
  The generic multi-tag parser had no remaining consumer and left with its comparison header.
- **Display test interfaces.** At `15f0158`, the [display and scanout interfaces](../crates/driver-display/src/)
  dropped seven unused or test exports and restricted five HDR, SDR and tint helpers to hosted builds. After
  `062db75`, [direct HDR cases](../crates/driver-display/src/scanout/tests/hdr.rs) replaced those five helpers.
  Cases for [monitor identity](../crates/driver-display/src/tests.rs),
  [pointer words and redraw state](../crates/driver-display/src/scanout/tests.rs) replaced the other three
  test exports. The [HDR cases](../crates/driver-display/src/scanout/tests/hdr.rs) now include the
  independent color calculations. Keep [scanout](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/drivers/scanout_host_test.cpp) for the native
  buffer checks and volatile cursor stores.
- **HDMI connection.** At `7c9ef907`, [Rust](../crates/driver-display/src/link/sink.rs) selects the next
  write and delay. The [native adapter](https://github.com/nikhil-pandey/pectin/blob/e055d43d2b646c06758216031cec670494fa7287/crates/driver-display/native/sink.hpp) holds the HDMI lock
  and retries mapping for each attempt after Rust returns. At `eb1befc6`, [connector polling](../crates/driver-display/src/hotplug/watch.rs)
  shares the existing monitor state machine and checks the first detailed timing in an add-on record.
  Keep mode programming and display change ownership in the driver. Check both sides of a cable change.
- **Notifications.** [Rust](../crates/driver-display/src/hotplug.rs) selects a notification client
  slot and decides which registrations to reject, rights to release and callbacks to disarm.
  [`NotifyTable`](../drivers/display/display_hotplug.hpp) still owns the 16 records, applies changes under the
  lock and builds async references. [The driver](../drivers/display/display_bcm2712.cpp) releases replaced
  or removed Mach rights after unlocking.
- **Scanout.** [Rust](../crates/driver-display/src/scanout.rs) classifies the HVS latch result, computes plane
  pointer words, checks that the same job owns the slot across a GPU wait and checks redraw eligibility.
  [The driver](../drivers/display/display_bcm2712.cpp) still owns register access, barriers, plane publication,
  locks, waits, surface retention and interrupts. Check missed flips, cursor movement and hot-plug on two
  displays in the final Pi pass.
- **Register sequences.** The plans in [`Setup::apply_checked`](https://github.com/nikhil-pandey/pectin/blob/8d64de05b2184b63e153554768d0a9f736dae17c/drivers/display/descriptor_setup.hpp),
  [`preflight` and `execute`](https://github.com/nikhil-pandey/pectin/blob/8d64de05b2184b63e153554768d0a9f736dae17c/drivers/display/ordered_ops.hpp), [`valid` and `run`](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/drivers/display/static_program.hpp)
  and [`start_output` and `stop_output`](https://github.com/nikhil-pandey/pectin/blob/e055d43d2b646c06758216031cec670494fa7287/drivers/display/output_engine.hpp) depend on compile-time tables,
  device lifetime and ordered callbacks. First compare validation, first-failure results and the exact write
  trace with the [KMS workload](https://github.com/nikhil-pandey/pectin/blob/873a302e276faf3eb7f3113f8415e2f6d4eadbe4/tests/drivers/hdmi_kms_notify_test.cpp). Keep register access, waits, fences
  and the shared clock lock native. [`make_plan`](https://github.com/nikhil-pandey/pectin/blob/a5d53521405a3f4f5d28b64721807b3ec88dda46/drivers/display/board_clock.hpp) already calls Rust at
  runtime while retaining C++ constant evaluation. The four
  [included entry points](https://github.com/nikhil-pandey/pectin/blob/a5d53521405a3f4f5d28b64721807b3ec88dda46/drivers/display/hdmi_kms_entrypoints.inc) count with the driver.
- **Audio.** [Rust stream setup](../crates/driver-audio/src/format.rs) validates the clock recovery parameters,
  rounds CTS and computes the MAI control, channel mask and map, packet and recovery words.
  [The native caller](../drivers/audio/hdmi_audio_bcm2712.cpp) retains register programming. At `1157536`, the
  [IOAudioFamily adapter](../drivers/audio/hdmi_audio_iokit.cpp) began checking stream identity before passing
  format and rate decisions, speaker counts and buffer bounds to Rust. Keep the device clock, register waits,
  DMA ownership and engine callbacks native. Run the
  [formats](../crates/driver-audio/src/format/tests.rs) and [packet slot](../crates/driver-audio/src/link/tests/packet.rs)
  workloads, then check live rate changes and teardown. The formats fixture exercises speaker layouts through
  the production [rate parser](../crates/driver-audio/src/sink.rs) after retiring `pectin_audio_has_speakers`.

### Capture, decode and GPU

- **Camera.** At `8c2e527`, [three direct Rust cases](../crates/driver-camera/src/tests.rs) took over IMX219
  exposure and gain, D-PHY rate lookup and UVC string checks. Six hosted exports retired. The
  [native fixture](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/drivers/cam_rp1_host_test.cpp) still checks the device interface and uses the
  [original BT.601 calculation](../drivers/camera/cam_rp1_regs.hpp) for comparison.
  At `cf7bfa2`, the standby test moved to Rust, checking address `0x10` and failure at each sensor write.
  At `ccd8cfe`, [I²C and NV12](rust-retirement.md#remaining-hosted-driver-helpers) moved to direct Rust cases.
  The Rust-linked C++ fixture still exercises recovery through the production probe on the same simulated bus.
  At `4f4f306`, [Rust](../crates/driver-camera/src/uvc/descriptors.rs) builds the 229-byte UVC template.
  [Initialization](../crates/driver-camera/src/ffi.rs) copies all three sections with volatile stores
  before applying the port identity and streaming controls. The [C++ template](../drivers/camera/cam_uvc_proto.hpp)
  remains available for comparison. At `985f7c8` and `af67017` the [Rust pump](../crates/driver-camera/src/uvc/pump.rs)
  gained stream reset, frame selection, publication, deadlines and packet timestamps. EP0 returns both
  USB settings and sensor units. The [bridge](../drivers/camera/cam_uvc_bridge.cpp) retains sensor I/O,
  locks and USB completion. At `af67017`, [`advance_frame_isr`](../drivers/camera/cam_rp1_csi.cpp)
  used Rust for the DMA register sequence. At `357648e` the [capture operation](../crates/driver-camera/src/capture.rs)
  also checks the 16 MiB slot limit and selects the next buffer on frame end or acknowledgement. It
  calls the shared PCIe conversion directly. The driver retains the barriers and publishes the sequence.
  At `44f1d53` the same crate starts the D-PHY and CSI receiver and arms the first slot. If sensor
  stream-on fails, it stops the channel and PHY. Only a live stream also clears status and masks interrupts.
  Check [camera fixtures](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/drivers/cam_rp1_host_test.cpp)
  and a live CAM0 stream through stop and restart.
- **HEVC.** At `2c8fd2e`, the [kernel service](../drivers/video/hevc_service.cpp) began using the
  [driver](../crates/driver-hevc/README.md) for sizing, FIFO validation and both register lists. Host
  comparisons used [the command archive](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/hevc-commands/src/ffi.rs) until `7dae6379`. The
  [VideoToolbox session](../crates/hevc-videotoolbox/src/engine_kernel.rs) calls the Rust size planner directly.
  At `8d9fe78`, the [mapping cursor](../crates/driver-hevc/src/address.rs) took over
  stream, FIFO, prediction, coefficient, output and motion window order, chroma offsets and table counts.
  Both passes use the same cursor. The native driver still supplies physical segments.
  Keep descriptor traversal and page-table publication native. [`phase`, `run` and
  `isolate`](../drivers/video/hevc_engine.cpp) synchronize hardware and interrupts. The
  [identity test](../crates/driver-hevc/src/identity/tests.rs) cannot establish live mapping and decode parity.
  Check seek, failure and session teardown on the Pi.
- **GPU.** [Rust address resolution](../crates/driver-gpu/src/memory.rs) checks the indexed buffer and byte
  range. [Submission](../crates/driver-gpu/src/submission.rs) validates command, transfer and compute endpoints
  for direct and queued jobs. It keeps every explicit handle in order and appends each missing implicit handle
  once. [Native code](../drivers/gpu/v3d71_hw.cpp) supplies buffer bounds, authorizes access under the lock and
  retains pinning, cache maintenance, `run_pair` and interrupt completion.
  At `160a214`, [cache decisions](../crates/driver-gpu/src/submission.rs)
  and [counter deltas and clamping](../crates/driver-gpu/src/performance.rs) moved to Rust. Native code
  continued to deduplicate mappings until `51e4144`. Rust now compacts the pinned spans in place.
  Only a retained mapping suppresses an alias. Native code performs cache operations after unlocking.
  At `3e0a65b`, the [queue](../crates/driver-gpu/src/queue.rs) took over overlap, paired retirement and
  result snapshots. The worker frame grew from 2,576 to 2,624 bytes in both diagnostic modes. Keep
  the release store and wakeup address intact. Review [shared fault ownership](issues/open/109-gpu-fault-ownership.md)
  separately from the Rust completion record.
  [The service](../drivers/gpu/v3d_service.cpp) reads the clock and publishes the sampled percentages.
  Preserve the first sample, counter rollback and overlapping renderer and tiler time.
  [Rust cases](../crates/driver-gpu/src/tests.rs) cover wide addresses and lengths directly. The
  [GPU workload](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/drivers/gpu_host_test.cpp) now checks native index mutations through the production
  endpoint callback after retiring `pectin_gpu_resolve`. It exercises [diagnostic helpers](https://github.com/nikhil-pandey/pectin/blob/ed9a47f7844120c812a41bc409fa73f5a01b4608/drivers/gpu/diagnostics.hpp)
  too. Confirm a production caller before scheduling a separate port of those benchmark functions.

### Storage and networking

- **Callback review.** The [driver table scan](rust-ffi.md#driver-callback-tables) at `e00e009`
  identified four storage routes, including the SD inspection route already visible in the synthetic
  image. Separate status and register calculations from live transfers, recovery and queue publication.
- **Startup callbacks.** At `4c656cf`, [SD negotiation](../crates/driver-sdhci/src/bus.rs) took over
  both host controls and the divider calculation. Gate the clock and configure pins before reading
  the source. At `48fbc1f`, [NVMe startup](../crates/driver-nvme/src/controller.rs) took over status
  polling and cursor initialization. A ready status at the deadline succeeds. Keep the existing
  100 µs delay, wrapping elapsed time, DMA clearing and barrier before queue publication.
- **NVMe polling and host memory.** At `2b9845a`, [polling](../crates/driver-nvme/src/polled.rs) began
  using the same Rust page lists and command tags as ordinary I/O. Acknowledge each polled completion.
  At `ce4d164`, [host memory](../crates/driver-nvme/src/host_memory.rs) took over allocation attempts and
  publication order. At `7362b7c` the [admin queue](../crates/driver-nvme/src/ffi/admin.rs) began preparing
  Identify, SMART and cache commands directly. Native code still serializes the queue and owns DMA.
  Check [late completion after timeout](issues/open/104-nvme-timeout-mapping.md) separately.
- **NVMe I/O.** At `077932b`, [requests](../crates/driver-nvme/src/request.rs) began calling
  [block planning](../crates/driver-block/src/block.rs) directly. Preserve one deadline per batch, release
  slots before a single-command read retry and stop at the first unrecovered failure. The
  [queue adapter](../crates/driver-nvme/src/ffi/io.rs) shares completion with interrupts. The native driver
  holds the IRQ lock, orders volatile reads and DMA, wakes matching tags and rings the doorbell.
  Separate polled access remains subject to [P073](issues/open/073-nvme-polled-completions.md).
- **NVMe administration.** At `290ca95` and `7891679`, [the queue](../crates/driver-nvme/src/queue.rs)
  took over command IDs, cursor advances, acknowledgements and failure decisions for startup and
  standalone admin requests. Tag each private submission in place to avoid [P100](issues/fixed/100-nvme-command-copy.md).
  Native code serializes the queue, orders DMA, reads completion slots, rings doorbells and waits.
  Copy the reply before acknowledgement because the controller can immediately reuse its slot.
  [Interrupt and polled I/O](issues/open/073-nvme-polled-completions.md) remain a separate concern.
- **SD tuning and retries.** At `2a32b02`, [the bus](../crates/driver-sdhci/src/bus.rs) began
  issuing CMD6 and CMD19 directly through the command engine. Preserve the 150 ms tuning budget,
  40 attempts and reported count of 41 on exhaustion. At `60e328f`, [retries](../crates/driver-sdhci/src/retry.rs)
  took over CMD12, retuning, health and speed reduction. Count a command only once across recovery.
  Check both card identity and capacity after initialization and restore the original read-only state.
  The native driver still owns each DMA or programmed transfer and the initialization callback.
- **SD requests and inspection.** At `3c38ea7`, two separate kernel archives began using
  [driver-block](../crates/driver-block/). At `460c128`, [submission](../crates/driver-sdhci/src/ffi/io.rs)
  began checking liveness per chunk. Direct DMA borrows its physical runs only through the attempt.
  Raw requests always use the controller buffer. At `d62631b`, [inspection](../crates/driver-sdhci/src/ffi/inspect.rs)
  began using retry directly. End every sector borrow before starting another transfer. Native code copies
  the verified 512-byte header because the freestanding slice copy and the byte loop both used x18.
  Track [write data during a speed reduction](issues/open/103-sd-recovery-buffer.md) separately.
- **SD initialization.** At `cf1ce10`, [identification](../crates/driver-sdhci/src/start.rs) took over
  card activation and the CMD11 voltage change decision. Publish CID, RCA and capacity as each succeeds.
  Read SCR and SD Status independently. At `cf2a955`, [recovery](../crates/driver-sdhci/src/ffi/retry.rs)
  began calling initialization directly. An initial probe clears health and samples card detect before
  power-up. A speed reduction retains the counters and skips detection. The recovering flag prevents a
  second reduction during verification. Each invocation owns its reply and transfer records. The locked
  controller still owns the rails, clock, GPIO, register mapping and shared scratch area.
- **SD transfers.** At `687344d`, [negotiation](../crates/driver-sdhci/src/bus.rs) began reading
  one or four sectors twice through Rust retry. Retain the first snapshot at byte 4096 in the
  controller buffer. Nested recovery uses distinct command and response storage. At `274b010`,
  [the engines](../crates/driver-sdhci/src/engine.rs) took over register sequencing and timeouts.
  Finish writing the descriptor table before cache maintenance. A programmed block error
  acknowledges status without reading command diagnostics. The controller retains mapped memory,
  volatile block transfers, barriers, timers and kernel logging.
- **Block transfers.** At `1fe7d57`, [one request](../crates/driver-block/src/block.rs) started
  handling chunk progress, up to 128 SD physical segments and buffered attempts. Check card state on
  every chunk. A failed direct transfer gets a buffered attempt. Count bytes only after both operations
  succeed. The [controller](../crates/driver-storage/README.md) retains live locks, DMA and copies.
- **NVMe.** Rust formats the [revision](../crates/driver-nvme/src/identify.rs) and splits nonempty
  [discard and unmap requests](../crates/driver-nvme/src/trim.rs) into ranges with 32-bit block counts.
  At `a10e5d7`, discard began checking each chunk against live capacity in Rust. Unmap checks each extent
  before adding it to a 64-entry batch. Earlier submissions stand on later failure. The
  [driver](../drivers/storage/nvme/nvme_bcm2712.cpp) reserves the slot and publishes ranges to DMA.
  Rust shares [PCIe addresses](../crates/platform-pcie/src/lib.rs) with RP1 and forms the command.
  Submission releases the same slot on both success and failure.
  The formatter uses [constant division](issues/fixed/089-nvme-revision.md) to avoid linking a panic handler.
  The [NVMe workload](https://github.com/nikhil-pandey/pectin/blob/844f343917ed950db0ee229b1a8a35eac318ea21/tests/drivers/nvme_host_test.cpp) exercises command generation.
  Check live discard and [polled completion ownership](issues/open/073-nvme-polled-completions.md)
  separately before changing queue ownership.
- **SDHCI.** At `8c2e527`, [direct Rust tests](../crates/driver-sdhci/src/tests.rs) replaced two hosted
  exports for the 256 current-limit inputs and the CRC-32 vector. The
  [native card fixture](https://github.com/nikhil-pandey/pectin/blob/844f343917ed950db0ee229b1a8a35eac318ea21/tests/drivers/sdhci_host_test.cpp) checks the negotiated limit independently.
  Test media and repaired headers still use the
  [original checksum](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/drivers/storage/sdhci/card_layout.hpp) for comparison.
  At `647777a`, [the partition code](../crates/driver-block/src/gpt/card.rs) took over the complete inspection,
  including backup eligibility, reconstruction, comparison with the recorded GPT-order UUID and read-back.
  The [controller adapter](../crates/driver-sdhci/native/card_layout.hpp) still copies the verified header
  and completes each transfer before Rust borrows the buffer. The native copy avoids the
  [reserved-register constraint](issues/open/082-reserved-register.md).
  The checksum case moved into the [storage cases](../crates/driver-block/src/gpt/tests.rs).
  Rust now interprets [card presence and voltage replies](../crates/driver-sdhci/src/card.rs), checks card
  identity during recovery, applies the [reduced speed limit](../crates/driver-sdhci/src/bus.rs) and plans
  [ADMA and PIO attempts](../crates/driver-sdhci/src/transfer.rs), including stop commands and retuning.
  [The driver](../drivers/storage/sdhci/sdhci_bcm2712.cpp) still samples pins, checks removal, issues commands,
  switches rails and owns timing, buffers and interrupt acknowledgement. Check boot, sustained I/O and removal.
  [Apple raw I/O](../crates/driver-storage/src/apple_block.rs) requires
  separate live checks for `transfer` and `raw_disk_for_driver`.
- **Ethernet.** Through `bc0c6d1`, [Rust](../crates/driver-ethernet/README.md) owns PHY probe, configuration,
  MDIO sequencing, ring startup, transmit admission and publication, reclamation and receive budgets.
  [Link polling](../crates/driver-ethernet/src/gem.rs) reads the latch-low bit twice and distinguishes carrier
  transitions from changes in negotiated speed or duplex. [The driver](../drivers/ethernet/eth_rp1_macb.cpp)
  reconfigures the MAC and delivers link events. Keep
  DMA mappings, volatile stores, barriers and mbuf effects native. Both worker probes take the
  [appropriate ring lock](issues/fixed/121-ethernet-ring-locks.md) separately. Check the
  [linear copy](issues/open/122-ethernet-copy.md) before treating the fallback as verified.
  The [Rust workload](../crates/driver-ethernet/src/tests.rs) covers link changes and queue setup.
  The [descriptor fixture](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/drivers/ethernet_descriptors_test.cpp) retains stores, fences and packet release.
  Also run the [interface workload](https://github.com/nikhil-pandey/pectin/blob/18b1e532f91c0fc2e38042fb37770782132b15b3/tests/drivers/ethernet_interface_test.cpp), then check a cable
  disconnect and reconnect in the final Pi pass.
- **Bluetooth firmware handoff.** At `c19d85db` [Rust](../crates/driver-bluetooth/src/hcd.rs) computes
  the page range and checks the mapped bytes with the shared firmware reader. Only the expected address,
  length, checksum and descriptor verdict survive release of the property. The mapper receives a page
  plan so it can call `map_pages` without another trip into Rust. Verify a cold start and a failed map
  on the reference board.
- **Bluetooth.** At `9929916` the [cold boot exchange](../crates/driver-bluetooth/src/boot.rs) uses
  [aligned reads](../crates/platform-firmware/src/radio.rs), [HCD headers](../crates/driver-bluetooth/src/hcd.rs)
  and [H4 replies](../crates/driver-bluetooth/src/h4.rs) directly. The [driver](https://github.com/nikhil-pandey/pectin/blob/e055d43d2b646c06758216031cec670494fa7287/drivers/bluetooth/bluetooth_cyw43455.cpp)
  supplies register access, clock and sleep operations, board address lookup, power and logging. Review
  [command deadlines](issues/open/125-bluetooth-deadline.md) and [port logs](issues/open/127-bluetooth-session-log.md). The
  [port model](../crates/driver-bluetooth/src/tests/worker.rs) now reaches the [Rust worker](../crates/driver-bluetooth/src/port.rs)
  through the locked port. At `1fdde29` only occupied ring slots are read. The worker reserves 260 bytes
  for a reply and keeps partially sent commands across flushes. At `a99b21e` [Rust](../crates/driver-bluetooth/src/session.rs)
  also selects port status, line events and wake actions. The 28-byte session excludes both the native
  client flag and the counters used by the unlocked log. The [shared serial definitions](../crates/driver-serial-stream/)
  preserve distinct low-water rules. Bluetooth requires less than a quarter of the queue, PL011 accepts
  exactly a quarter too. Check cold initialization
  and pairing with Wi-Fi active.
- **SDIO discovery.** At `93af4d5`, [Rust](../crates/driver-wifi/src/sdio.rs) began reading the CIS
  pointer, selecting backplane windows and planning aligned word reads. A failed window write invalidates
  the cached window. A failed data read retains it. [Native code](https://github.com/nikhil-pandey/pectin/blob/6a2d43a1a26dba5c63c581599440b931d5d2cbc5/drivers/wifi/sdio_bcm2712.cpp) owns
  command execution and logging. It publishes cores only after successful enumeration. Returning the
  52-byte structure by value triggered a copy using the reserved x18 register. Keeping the original
  scratch record in the caller passed the freestanding checks.
- **Wi-Fi.** [Native scan callbacks](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/drivers/wifi/cyw43455_link.cpp) supply a candidate rank.
  [Rust](../crates/driver-wifi/src/station.rs) checks eligibility, breaks ties by signal strength and copies
  the selected BSS fields. A [bounded copy and borrowed scan record](issues/fixed/090-wifi-copy.md) keep
  generated code clear of the reserved x18 register. [Station reports](../crates/driver-wifi/src/reports.rs)
  normalize country codes and populate beacon, traffic and extended BSS records for 26B131.
  [The registry](../drivers/wifi/wifi_native_registry.cpp) retains locking and station state. Firmware transfer,
  DAT1 handling, key lifetimes and framework submission also remain native. Run the
  [Wi-Fi workloads](../tests/wifi.sh) and check scan, join and roaming on hardware.

### Early boot and CPU support

- **Stage 1.** [Console selection](../crates/platform-rp1/src/console.rs) and bounded [boot arguments](../crates/platform-rp1/src/boot.rs)
  feed the [pre-MMU helpers](../crates/platform-rp1/src/stage1.rs). The assembly caller receives the UART
  route and flags in X0 and X1. USB uses four-byte-aligned window stores. Volatile PCIe loads and stores keep
  the original barriers. Check serial and quiet boots, both USB controllers and a USB root device. The later
  [USB driver](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/usb/apple_usb.cpp) calls Rust through [the PCI bridge](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/usb/apple_usb_bridge.hpp).
  Its [DMA callbacks](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/usb/apple_usb_dma.cpp) own physical mappings and cache maintenance.
- **Shared C headers.** [Rust arithmetic](../crates/kernel-el1/src/arithmetic.rs) handles FlagM results,
  translated AXFLAG, load extension and integer rounding. [Rust IRQ policy](../crates/kernel-el1/src/irq.rs)
  handles ownership. [Scalar](../crates/kernel-el1/src/float.rs) and [complex](../crates/kernel-el1/src/complex.rs)
  operations select operands and fold results in Rust. [The two native assembly calls](../crates/kernel-el1/src/instructions.rs)
  perform arithmetic while preserving live state. At `f99f352`, [EL1](../crates/kernel-el1/src/memory.rs)
  switched to Rust for [FlagM slot indexing](../crates/kernel-el1/src/kept_sites.rs) and
  [scalar transfers](../crates/kernel-el1/src/scalar.rs). A split transfer resolves both 4 KiB spans before
  touching either. Address translation and direct-map accesses still use assembly.
  [Root search](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/kernel/runtime/root_search.cpp) now checks the 16,384 slots in
  [`kept_sites.h`](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/kernel/translation/kept_sites.h) at the allocation site.
  The [fast path](../kernel/translation/fast_path.S) computes the same index.
- **EL1 production link.** At `dcb8082b` the seven C calls had all retired. The
  [flag scan](../crates/kernel-el1/src/flag_sites.rs) preserves the separate site reads, 512-word window,
  32 pending branches and 2,048 steps from [the C reference](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/flag_sites.h).
  [Integer vector emulation](../crates/kernel-el1/src/lanes.rs) uses the saved operands without live SIMD.
  The [GIC implementation](../crates/kernel-el1/src/gic.rs) distinguishes word indices from software
  interrupt byte offsets. [Hardware access](../crates/kernel-el1/src/hardware.rs) retains the mapped
  bank lifetimes and volatile operations. The [link check](rust-migration.md#cpu-translation-and-el1-without-c-adapters)
  includes the following cache routines. Verify IRQ delivery, emulation and live register preservation
  on the reference board.
- **CPU comparisons.** From `3ed2fff8` the [CPU harness](../tests/cpu/run.py) uses Rust and independent
  probes. The [host converter](../crates/tools-cpu-translate/src/main.rs) and
  [EL1](../crates/kernel-el1/src/shim.rs) call the [shared Rust classifier](../crates/kernel-a76/src/lib.rs)
  directly. [Interrupt controller coverage](../crates/kernel-el1/src/gic/tests.rs) lives in EL1.
  Verify the translated image digest and live exception handling separately.
  Check the [16 KiB EL1 limit](../kernel/translation/el1.py) and [reserved register](issues/open/082-reserved-register.md).
- **Kernel ABI.** [`MmioRegion::map`, `clone_vtable`, `set_vslot` and `install_vptr`](../kernel/runtime/vma2_kpi.hpp)
  own mappings and the native calling convention. Keep them with [IOKit registration](https://github.com/nikhil-pandey/pectin/blob/96b915a67d8af403fa5d9c61bbafd399ac787e1e/kernel/runtime/iokit.cpp),
  [accelerator callbacks](../kernel/runtime/aes_accel.cpp),
  [hardware identity acquisition](../crates/kernel-keystore/src/board.rs)
  and [root discovery effects](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/kernel/runtime/root_search.cpp). The Rust page bounds, process matching,
  startup transitions and journal metadata are already [mapped separately](rust-migration.md#phase-14-nvram-and-kernel-runtime).

## Reproducing and updating the inventory

Use a consistent revision for the source, generated 26B131 interface headers and caller lists. Start with
the tracked inputs and compare the output to the directory counts above.

```sh
git ls-tree -r --name-only 78de17a -- drivers platform kernel |
  grep -E '\.(c|cpp|h|hpp|inc)$' | cut -d/ -f1 | sort | uniq -c
```

1. Parse the two [driver source lists](../kernel/interfaces/build.py) with Clang's C++20 freestanding AArch64
   flags, include paths and `PECTIN_RUST_{BOARD,DISPLAY,IOKIT,RP1,WIFI}` defines. With
   `PECTIN_WIFI_NATIVE_RUNTIME=1` and `PECTIN_EL2_DIAGNOSTICS=0`, omit `cyw43455_debug.cpp` and include
   `NATIVE_WIFI_SOURCES`. This gives 56 units and 2,272 sites. With those values reversed, use `SOURCES`
   alone. Its 47 units give 2,129 sites, adding 17 in [the debug station](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/wifi/cyw43455_debug.cpp)
   and `publish_entry_classes` in [v3d_service.cpp](../drivers/gpu/v3d_service.cpp).
2. Parse both [Stage 1 helpers](../kernel/pack.py) without the driver defines. Their 41 sites add 21.
   Parse the EL1 and host bindings above as C with their respective include paths and targets. Their 36
   header sites add 35 because [root_search.cpp](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/kernel/runtime/root_search.cpp) also includes `kept_sites.h`.
3. For each pass walk libclang cursors recursively, including local classes. Use `clang_isCursorDefinition`
   for functions, methods, constructors, destructors, conversions and function templates. Exclude lambdas,
   defaulted methods, implicit bodies, declarations, macros and template instantiations. Deduplicate by
   normalized repository path and spelling line of the name. No two counted names share a line at this revision.
   Restrict paths to the tracked inputs above. The selected totals are 1,551 in `.cpp`, 753 in `.hpp`,
   38 in `.h` and four in `.inc`. Crate adapters, generated files, assembly and test sources are outside this count.
4. Define `PECTIN_CPP_REFERENCE`, remove the Rust defines and repeat. Include the debug unit, the nine legacy C
   sources with the Pi paths enabled, the two unlisted C++ units and standalone comparison headers. Parse
   include-only fragments through their owners. Subtract every selected site before classifying the remainder.
   [freeze_probe.cpp](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/kernel/runtime/freeze_probe.cpp) supplies `rd_isr`, `sample_this_cpu`, `log_event`,
   `probe_thread` and `start`. [wifi_native_scan_worker.cpp](https://github.com/nikhil-pandey/pectin/blob/873a302e276faf3eb7f3113f8415e2f6d4eadbe4/drivers/wifi/wifi_native_scan_worker.cpp)
   supplies `run_passive_wcl_scan`. Neither file appears in the source lists. Keep both at their original paths
   for upstream changes. Confirm a consumer before porting either. The separate
   [scan event callbacks](https://github.com/nikhil-pandey/pectin/blob/873a302e276faf3eb7f3113f8415e2f6d4eadbe4/drivers/wifi/wifi_native_scan_events.cpp) are built.

When a caller changes, recheck its preprocessor branches and the other consumers of shared headers. Record the
selected replacement and host evidence in the [file map](rust-migration.md#driver-and-metal-source-map). Keep
the [8 GB Pi 5 checks](rust-migration.md#remaining-native-work-and-hardware-gates) and retirement independent.
