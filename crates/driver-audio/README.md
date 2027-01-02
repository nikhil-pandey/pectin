# Pectin HDMI audio driver

The [format logic](src/format.rs) enumerates signed LPCM records in channel, depth and rate order, validates
requested rates and ring ranges, and chooses speaker counts from [sink capabilities](src/sink.rs).
The [IOAudioFamily callbacks](../../drivers/audio/hdmi_audio_iokit.cpp) check PCM and stream identity
before lending a format record. Rust ignores the driver tag on input and sets it to zero on output.
A supported request for the current format succeeds while playing. A different supported format requires
the engine to pause first.

During startup and refresh, Rust resumes enumeration after each synchronous IOAudioFamily call
and reloads the engine's masks. As in `drivers/audio/hdmi_audio_iokit.cpp` at `aef3f12e`, the
same sample rate supplies both bounds. A final mask read determines the two, six or eight speaker
labels. The [native publisher](../../drivers/audio/hdmi_audio_iokit.cpp) creates and releases the
IOKit array and its numbers.

The [watchdog](src/transport.rs) follows `drivers/audio/hdmi_audio_iokit.cpp` at `789c6344`.
It arms for 100 ms with DMA interrupts or 4 ms when polling. After advancing the progress
timestamp, Rust reports a polled ring wrap to IOAudioFamily through the native time conversion
callback, including a wrap to frame zero. It then publishes both frame words and reloads the
progress timestamp with relaxed ordering. An interrupt can have published a newer time. A link
change stops the stream immediately, and an unchanged position times out after 64 ms. A frame
query acquires the engine's running flag before reading the pinned DMA cursor. Stopped engines
and invalid cursor samples use the last published frame.

The [link reader](src/link.rs) guards each register read and confirms the sink generation before publishing
a snapshot. As in `drivers/audio/hdmi_audio_bcm2712.cpp` at `fac3ac6c`, each check acquires the same
32-bit state published by the hot-plug handler. The driver lends the address of that static word for
direct atomic reads. The [stream plan](src/stream.rs) decodes the clock, filters rates by packet capacity, and prepares the
MAI settings, HDMI InfoFrame and IEC status for a supported stream. Rust also selects the DMA request for
the chip revision. Startup requires a generation match after all eleven writes. Shutdown counts both stores
even if a notification arrives immediately after the second one. The
[native driver](../../drivers/audio/hdmi_audio_bcm2712.cpp) retains the register mappings and buffer storage.

Audio and display share the [HDMI parameters](src/hdmi.rs) from `drivers/display/hdmi_clock_bcm2712.hpp`
and `core_positions.hpp` at `0186cf06`. Both use the same Q9.22 multiplier, divider and clock bounds.
Only audio readback allows 50 Hz of rounding at the oscillator limits. The packet definitions keep the
AVI, audio and HDR enable bits separate from their packet RAM offsets.

The display lends [boot sink storage](native/format.hpp) exclusively during capture. Following
`drivers/audio/hdmi_audio_bcm2712.cpp` at `5dba7249`, Rust checks the EDID and HVS revision and
saves the rates, EDID and up to 31 name bytes before publishing readiness with a release store.
The [parser](src/sink.rs) rejects a bad base checksum and skips invalid extensions.
Updating only changed bytes of the initialized EDID array avoids a freestanding copy using XNU's
reserved x18. The native layout header retains the format and transport credits.

The [sink transitions](src/link/notifications.rs) follow `drivers/audio/hdmi_audio_bcm2712.cpp`
at `50e0de94`. Audio and the display driver share [invalidation](src/generation.rs) through
`//crates/driver-audio:generation`. The Rust library sets the flag with release ordering. Only the first
invalidation of a ready link reads its port and logs to IOLog and then the UART. The standalone
`native` build supplies the audio C interface. A matching EDID on a ready link leaves the generation alone.
Following the driver at `bf65fdaf`, a changed, supported EDID invalidates
the link before Rust replaces the rates, bytes and length. The port, revision and name stay available
to other readers throughout this change. Only a successful compare-exchange publishes the new
generation and allows native callback delivery. The parser fills the caller's nine-byte rate record
in place to avoid a freestanding copy routine that uses x18.

[Sink and DMA callbacks](src/ffi/callback.rs) follow `drivers/audio/hdmi_audio_bcm2712.cpp` at
`6eb0a91a`. Rust stores the context before publishing the address of a static function pointer
with release ordering. Delivery acquires the handler before loading the context. A successful
reconnect finishes both log calls first. A DMA wrap acknowledges the interrupt and samples the
timestamp first. The [IOAudioFamily handlers](../../drivers/audio/hdmi_audio_iokit.cpp) retain
the refresh timer and engine lifetime checks.

The primary display admits one change at a time. Reconnect can run outside the HDMI guard and
invalidate the sink after the reader's last generation check. To avoid a data race, boot and
reconnect store each of the nine masks with a relaxed byte atomic. Rate enumeration and playback
use the same width and ordering for each load. The generation word retains release and acquire
ordering. As at `bf65fdaf`, an overlapping read can observe masks from two generations. Check
format changes during hot-plug on the final Pi pass.

The [register interface](src/ffi/link.rs) borrows seven mapping records from
[the native driver](../../drivers/audio/hdmi_audio_bcm2712.cpp). Following `e6bd98c5`,
[preparation](src/link.rs) maps HDMI, MAI, packet RAM, the DVP controller, DMA10, the PHY and
the rate manager in order. The first failure stops preparation before preflight or allocation.
Both builds call [Mapping](../kernel-iokit/src/mmio.rs) directly. The [register script](src/link/tests.rs)
uses physical addresses as keys. It injects link changes and checks the shared lock and register
trace against independent window sizes and offsets. On hardware, each 32-bit
load ends with `dmb ld` and each store runs between `dmb st` and `dsb sy`.

The [timer probe](src/link/dma.rs) follows `drivers/audio/hdmi_audio_iokit.cpp` at `5e5ade2b`.
It checks presence against the current sink generation and checks the clock against the stream's
saved generation. Both must succeed before reading the DMA cursor. A failed cursor read leaves
the last frame unchanged while the link remains present. The native work loop receives the
rearm delay and link status, then rearms the timer or stops the engine through IOAudioFamily.

The [DMA10 window](src/link/dma.rs) replaces `drivers/audio/{dma_window,hdmi_dma_route}.hpp`
at `ebfacc23`. Compile-time checks bound the channel slot within the controller and verify the
original base and extent. Preparation checks the acquired sink state before returning the channel
for the firmware mask check. Rust uses the same window for mapping. The Rust slot fixture checks
both the selected channel and the mapping against its independent register trace.

The [initial ring](src/link/dma.rs) follows `drivers/audio/hdmi_audio_bcm2712.cpp` at `98f2af4b`.
The D0 override goes only to IOLog. Rust records the selected request before describing the silent
ring, then publishes the configuration after the system barrier. A failed description skips the
barrier and configuration write. The
[scripted cases](src/link/tests.rs) now enter through the same initialization routine.

Following `drivers/audio/hdmi_audio_bcm2712.cpp` at `7530025f`, Rust checks the link, DMA channel
and packet enable bit before pinning the buffer through [IOKit](../kernel-iokit/src/storage_ffi.rs).
The driver requests 393,216 ring bytes plus the 32-byte descriptor at 16 KiB alignment. Native
interrupt setup runs only after allocation. A failed description releases the idle allocation.
After successful setup the driver retains the pin for the boot, even on reset failure. The hosted
fixture keeps the original exact-size array and page-alignment check without IOKit page rounding.

The [DMA10 transaction](src/link/dma.rs) translates `drivers/audio/stream_transaction.hpp` and the
channel operations at `948ecf00`. Startup checks the generation between publishing the descriptor and
enabling the channel. A link change cancels the activation poll. Shutdown waits for outstanding writes,
then resets the channel and checks the descriptor again, even when the sink has disconnected. Both polls
allow 100 reads and pause ten microseconds after every mismatch. Rust reports the captured status
before rechecking the sink after a successful start.

The preflight check, interrupt acknowledgement and fault snapshot follow
`drivers/audio/hdmi_audio_bcm2712.cpp` at `946fdc6f`. After confirming the active link, preflight checks
the descriptor, channel and packet enable in order. Diagnostics collect eight channel words even when
the sink changes. Only a matching generation permits the five stream words and their log entry.
The [fault reports](src/link/diagnostics.rs) follow `drivers/audio/hdmi_audio_bcm2712.cpp` and
`platform/bcm2712/uart_log.hpp` at `e2cc3ae1`. They send the channel snapshot to the kernel and then
the UART before checking the running generation again. The same delivery order applies to a failed
packet restoration and a busy MAI. The driver packs the Darwin argument words for each fixed format
and calls [IOLog](../kernel-iokit/src/registration.rs) and the [boot console](../driver-gpio/src/console.rs)
directly. The start and finish reports at
`1a768668` preserve the 8-bit channel count and bit depth and the string arguments for the two
startup stages. Only the success flag returns to the C++ caller.

The interrupt handler acknowledges DMA10 before taking a timestamp. It can access the channel control
register independently of the display lock. As at `946fdc6f`, the device barriers order the individual
accesses and the engine checks its running flag after acknowledgement. Whether a pending interrupt can
overlap the stop or reset writes still needs verification on the Pi.

Audio and display share the [HDMI lock slot](../../platform/bcm2712/hdmi_access.hpp) from
`d5565395`. Rust holds the [IOKit guard](../kernel-iokit/src/lifetime_mutex.rs) through rate
enumeration, startup and both stop paths. It borrows the session only after acquiring the lock,
including when two callers race to allocate the first lock. If allocation fails, enumeration still
loads the sink generation. No stream registers or protected fields are accessed on that path.

The [session](src/link/session.rs) owns the active-low clock gate, packet and DMA shutdown flags from
`drivers/audio/hdmi_audio_bcm2712.cpp` at `cec6be16`. It restores only a gate this stream opened.
An engine stop may succeed with a pending packet once the transport is down. A failed channel reset
keeps the ring pinned and blocks restart, even after a later packet retry succeeds.
The native owner lends 88 bytes of aligned, initially zeroed storage under the display lock.
Rust keeps the layout checks from `native/record_loan.hpp` at `5f8d7918` and owns all fields.
The [transport stop cases](src/link/tests/packet.rs) check the original nine packet words,
enable bit and loan state. The [register fixture](src/link/tests.rs) uses the driver's lock
publication and guard with scripted operations. It covers allocation failure at start and
both stops, verifies each write under the guard and checks release after transport stop.

At startup Rust [builds the stream request](src/ffi/link.rs) from the borrowed port table,
DMA route and pinned buffer. As in `drivers/audio/hdmi_audio_bcm2712.cpp` at `47c71a1b`, the
generation acquire precedes the port lookup. The hardware path checks the descriptor, physical
address and CPU mapping. The fixture uses its original physical-address check. Both paths
read the boot record's rate masks only after probing the link.

The driver and [scripted registers](src/link/tests.rs) share the startup sequence from
`drivers/audio/hdmi_audio_bcm2712.cpp` at `10f145cd`. The session settles a previous loan before probing
the new sink, captures the new clock before opening the gate, and publishes the silent ring before
enabling DMA. The native driver supplies the system barrier. Rust sends the result to both loggers
before the final generation check or rollback. Rust borrows the plan in place to avoid a copy routine
that uses x18.
The ownership checks and rollback from `929b1267` bracket that diagnostic. A blocked start returns
without touching the existing stream. A failed acquisition rolls back only a stream it acquired.
Normal and transport-only stops use the same shutdown sequence under the display lock.

The freestanding build uses one code generation unit to keep record producers with their callers.
Splitting them pulled in a compiler copy routine using XNU's reserved x18. Keep the ARM64 object check
when changing the snapshot layouts or compiler.

The twelve compile-time cases from `tests/drivers/hdmi_audio_slot_test.cpp` at
`1c288223` check the MAI control words and channel maps in [format.rs](src/format.rs) and the C0 and D0 DMA requests
in [stream.rs](src/stream.rs). Rust also checks each six-bit MAI threshold and the DMA4 policy mask.
The MIT-licensed `drivers/display/mai_positions.hpp` and `drivers/audio/dma4_channel.hpp` supplied the remaining
native register fields. The nine-word packet layout from `drivers/audio/audio_image.hpp` is in
[stream.rs](src/stream.rs), with a native check on the mapped packet group size.

The [mix and erase loops](src/volume.rs) follow `drivers/audio/hdmi_audio_iokit.cpp` at `6cce5c6d`.
The [controls](src/volume.rs) at `68cda572` start at unity. Rust rejects volume levels outside
0 through 127 and treats any nonzero mute value as muted. After the native pointer checks, Rust
validates the stream and frame range before reading mute and, when unmuted, the target gain once.
For each frame, Rust advances the gain, writes the PCM buffer and publishes the gain before the HDMI
samples. Erasure fills the same range with silence only after IOAudioFamily erases the PCM buffer.
The [ring writer](src/transport.rs) translates
`drivers/audio/hdmi_audio_bcm2712.cpp` at `0022adac`. It preserves the separate relaxed status-byte reads
on each frame. The [DMA adapter](src/ffi.rs) copies the 32-byte descriptor behind the largest ring, then
publishes silence and live samples with 32-bit volatile stores. The caller retains the pinned mapping,
serializes clipping and completes the stores with the original system barrier, including empty
ranges. The applied gain uses a relaxed 32-bit atomic for the original per-frame load and store
without lending a writable native pointer. Iterating the supplied samples keeps a bounds-check panic
out of the freestanding link.

The [packet transaction](src/link/packet.rs) translates the HDMI slot operations at `1d7f4150`.
It keeps both nine-word snapshots under the display lock and updates the [loan](src/loan.rs)
only after reading back each word on the same link generation. On teardown a changed packet blocks
restoration. If suspension failed without a usable snapshot, a retry waits for the previous owner to
rearm its own packet. A new sink generation retires the loan without rewriting the new owner's bytes.
The native driver supplies the one-millisecond sleep and the two output templates.

Run `bazelisk test //crates/driver-audio:tests` for [format negotiation](src/format/tests.rs),
[restoration](src/loan/tests.rs), the simulated hardware slot and the
[direct volume workload](src/volume/tests.rs). It compares integer PCM conversion with an independent
floating-point calculation across all three depths.
The [ring cases](src/link/tests/ring.rs) translate the PCM16 and surround sweeps from
`tests/drivers/hdmi_audio_slot_test.cpp` and `stereo_reader.hpp` at `0022adac`. They check every PCM16
value and every generated surround frame against independent channel, parity and status expectations.
The startup and shutdown cases at `e0412a09` also check the descriptor after teardown, the MAI and HDMI
registers, all nine packet words, the DMA cursor on both sides of the ring boundary, short blanking and
the monitor's rate and layout restrictions. The [mapped cases](src/ffi/mapped.rs) at `7e87ad80` lend
aligned mock buffers to the driver's descriptor and sample writers. They check startup silence and
both ends of the ring before the full sample sweep. At unity gain, dividing the signed 24-bit words
by 2²³ is exact in binary32.
The [register fixture](src/link/tests.rs) and [packet retries](src/link/tests/packet.rs) translate the
portable failure cases from `tests/drivers/hdmi_audio_slot_test.cpp` at `2dd95007`. Both ports, both chip
revisions, both original enable states and all seven rates exercise dropped words, changed clocks,
interference, timeouts and retries. The [cancellation cases](src/link/tests/events.rs) at `2f070245`
measure the full read and write trace for each configuration, then interrupt each occurrence during
startup or restoration. They also interrupt the first, fiftieth and final packet sleeps.
The diagnostic rows from `e2cc3ae1` interrupt all fifteen DMA, presence and stream reads with and
without reconnection, check both output records and cover transient DMA status and activation timeout.
The last native cases at `d98e877e` now run in the same Rust fixture. Its [host adapter](src/ffi/mapped.rs)
checks the format conversions and calls libc `snprintf` separately for the kernel and UART records.
Both completed snapshots, the two transient status words, the activation timeout and each restore
deadline retain their formatted checks alongside the independent format strings and arguments.
The Rust event matrix uses the real atomic generation transitions at DMA activation.
The DMA and restoration rows at `b836665d` interrupt descriptor publication, activation, confirmation and
the first DMA delay. Each event covers a successful reset, a retained descriptor and a busy channel after
reset. The retry cases change each of the nine words, replace the link owner and exhaust the stop and
restart polls before one successful return. The [activation cases](src/link/tests/events.rs)
at `4c99a0bf` retain the scripted pin's physical address and buffer identity, reconnect the
saved EDID after cancellation and verify the restart guards. The [sink cases](src/link/tests/ring.rs)
check short blanking, hot-plug and callback counts before and after invalidation.
Check live rate changes and teardown during the
[final Pi pass](../../docs/rust-migration.md#final-pi-verification).
