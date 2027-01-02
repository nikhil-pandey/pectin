# BCM2712 VideoCore property channel

The [mailbox](../platform-mailbox/README.md), [RTC](../driver-rtc/README.md),
[System Information](../platform-bcm2712/README.md) and [power](../driver-power/README.md) drivers link
this Rust library into their separate kernel archives. Each archive keeps its own native exports and panic
handler. The channel library has neither. All four drivers borrow the same [native table](native/channel.hpp),
lock, DMA arena and late-reply counter from [vc_mailbox.cpp](../../platform/bcm2712/vc_mailbox.cpp).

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

The [power workload](../driver-power/src/tests.rs) uses the [Rust simulation](src/channel/simulation.rs)
to exercise the channel with a separate DMA buffer and a single reply queued on write. Only the host
test target enables the `simulation` feature. The [native FIFO](../../tests/drivers/mailbox_fixture.hpp)
still serves the display and mailbox comparisons. Verifying real interrupt, DMA and timeout behavior
remains part of the [final Pi pass](../../docs/rust-migration.md#final-pi-verification).
