# BCM2712 VideoCore property channel

The [mailbox](../platform-mailbox/README.md), [RTC](../driver-rtc/README.md),
[System Information](../platform-bcm2712/README.md), [display](../driver-display/README.md) and
[power](../driver-power/README.md) drivers link
this Rust library into their kernel archives. The shared startup archive and the other drivers all borrow
one [channel record](src/channel/device.rs), lock, DMA arena and late-reply counter from
[the mailbox owner](../platform-mailbox/src/ffi.rs). The [physical interface](src/channel/device.rs)
replaces the callback table and mailbox wait routine from
`platform/bcm2712/vc_mailbox.cpp` at `cea01a68`. The 72-byte record uses spare
bytes at offsets 3 and 68 for the atomic thermal flag and board revision. Native clients pass its
address as an opaque pointer. Boot discovery writes the
revision before concurrent readers start. The watchdog changes the thermal flag under the mailbox lock.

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
claim on the ISP and HEVC clocks and releases the lock after the exchange. Display selection and ARM/V3D
rates hold one guard across the transaction. A clock caller can access only these two rates with that
guard. The startup thread publishes the permanent lock and device windows before marking
the channel ready. [Channel setup](src/channel/device/setup.rs) replaces the mapping and IRQ paths in
`vc_mailbox.cpp` at `a5fffc73`. The board reader uses the same Rust preparation method as the power
driver. If mapping fails, preparation frees the lock and retains any successfully mapped page.

Governor startup registers the mailbox IOService with the permanent channel as its interrupt context.
It enables the service before requesting the EL2 relay for GIC interrupt 65. Failure at either step
unregisters the handler. Only a successful setup enables interrupt waits. The interrupt handler clears
the configuration register before waking all enrolled callers.

A waiting sender disables local interrupts, takes the same simple lock as the handler and checks the FIFO.
When the FIFO is empty the sender enables the interrupt and checks again before enrolling. It releases the
simple lock and restores the previous interrupt state before blocking. Before interrupt setup, the sender
keeps the original one-microsecond delay. Each DMA transfer uses volatile 32-bit words with one `dsb sy`
after publishing the request and one before reading the reply. Only the first sixteen failures are logged.

After the decoder claims both clocks, only its [clock requests](../platform-mailbox/src/decoder.rs) use
the channel’s dedicated write operation. It checks ownership and the target under the same mailbox lock.
A rate change also samples the thermal limit immediately before writing. The subsequent enable request
retains its own separate lock interval.

The [transport](src/transport.rs) drains stale replies before publishing each request. A full write FIFO
leaves the request unsent. A timeout after a write requires the completion barrier and records a reply to
drain next time. A matching reply requires the same barrier before copying back the entire frame, including
partial firmware errors. The frame and the DMA arena are distinct throughout.

On December 9, 2026 a delayed reply on the Pi was consumed by the next request. The old iteration limit left
subsequent replies out of step and the thermal watchdog could no longer read the temperature. The driver keeps
the 200 ms deadline, the overdue reply count and the check for both buffer address and property channel.

The [power](../driver-power/src/tests.rs) and [mailbox](../platform-mailbox/src/tests.rs) workloads share
a [Rust simulation](src/channel/simulation.rs) with one DMA buffer per request and a single FIFO reply on write.
The `Mailbox` and `Transfer` traits use static dispatch for both the simulation and the production driver.
The host targets enable `simulation` through a test dependency. The [native fixture at 7c4949aa](https://github.com/nikhil-pandey/pectin/blob/7c4949aa/tests/drivers/mailbox_fixture.hpp)
defined the reply conventions, including missing success codes and explicit failures. Real interrupts, DMA and
timeout behavior remain part of the [final Pi pass](../../docs/rust-migration.md#final-pi-verification).
The [display fixture](../driver-display/src/tests/kms/model.rs) also requires an immediate reply.
It rejects any FIFO delay, deadline wait or failure callback, as in `hdmi_kms_notify_test.cpp` at `2160ada4`.
