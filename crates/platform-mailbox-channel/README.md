# BCM2712 VideoCore property channel

The [mailbox](../platform-mailbox/README.md), [RTC](../driver-rtc/README.md),
[System Information](../platform-bcm2712/README.md), [display](../driver-display/README.md) and
[power](../driver-power/README.md) drivers link
this Rust library into their separate kernel archives. Each archive keeps its own native exports and panic
handler. The channel library has neither. The drivers borrow the same [native table](native/channel.hpp),
lock, DMA arena and late-reply counter from [vc_mailbox.cpp](../../platform/bcm2712/vc_mailbox.cpp).

The mailbox and display drivers share the [single-tag encoder and indexed display ID request](src/property.rs) and
[clock requests](src/clock.rs). These preserve the frame and display reply checks from
`platform-mailbox/src/{property,display,clock}.rs`. The display driver requests one clock operation
per mailbox lock interval while holding the separate HDMI lock. At boot it reads each display ID and its
settings in separate mailbox exchanges before checking that port's HVS plane.

The [fixed board and display requests](src/property.rs) from `platform-mailbox/src/property.rs` at
`34eecb81` also serve the [boot framebuffer decision](../driver-display/src/modes/firmware.rs). Display
count and ID require exactly one returned word. The physical size query checks both dimensions, while
VSYNC and virtual offset requests use the transport result.

[Framebuffer allocation, EDID and display selection](src/display.rs) moved from
`platform-mailbox/src/display.rs` at `587c489d`. The [display driver](../driver-display/src/modes/firmware.rs)
and [mailbox fixtures](../platform-mailbox/src/tests.rs) use these functions directly. Blanking one of
two outputs takes the channel lock once and keeps it through the attempt to select display zero again.

The board and power drivers call `Channel::command` directly. General VideoCore text commands advertise
1024 bytes of text and reserve a separate word for status. They require an answered tag, stop at the
first NUL and leave space for a terminator even on truncation. The decoder's clock measurement uses a
different capacity and checks its returned length separately.

A [channel request](src/channel.rs) acquires the mailbox lock on the calling thread, checks the decoder's
claim on the ISP and HEVC clocks and releases the lock after the exchange. A locked sender borrows an
already-held lock across a larger transaction such as display selection. Its caller has checked readiness and
owns clock arbitration. Callbacks run synchronously and must never retain a frame, reenter the channel or
unwind. The native adapter owns MMIO, interrupt waits, volatile copies, barriers and logging.

After the decoder claims both clocks, only its [clock requests](../platform-mailbox/src/decoder.rs) use
the channel’s dedicated write operation. It checks ownership and the target under the same mailbox lock.
A rate change also samples the thermal limit immediately before writing. The subsequent enable request
retains its own separate lock interval.

The [transport](src/transport.rs) drains stale replies before publishing each request. A full write FIFO
leaves the request unsent. A timeout after a write requires the completion barrier and records a reply to
drain next time. A matching reply requires the same barrier before copying back the entire frame, including
partial firmware errors. The frame and the native DMA arena are distinct throughout.

The [power](../driver-power/src/tests.rs) and [mailbox](../platform-mailbox/src/tests.rs) workloads share
a [Rust simulation](src/channel/simulation.rs) with one DMA buffer per request and a single FIFO reply on write.
The `Mailbox` and `Transfer` traits use static dispatch. Only hardware access uses the native callback table.
The host targets enable `simulation` through a test dependency. The [native fixture at 7c4949aa](https://github.com/nikhil-pandey/pectin/blob/7c4949aa/tests/drivers/mailbox_fixture.hpp)
defined the reply conventions, including missing success codes and explicit failures. Real interrupts, DMA and
timeout behavior remain part of the [final Pi pass](../../docs/rust-migration.md#final-pi-verification).
The [display fixture](../driver-display/src/tests/kms/model.rs) also requires an immediate reply.
It rejects any FIFO delay, deadline wait or failure callback, as in `hdmi_kms_notify_test.cpp` at `2160ada4`.
