# BCM2712 VideoCore mailbox

[Property encoding](../platform-mailbox-channel/src/property.rs),
[display validation](../platform-mailbox-channel/src/display.rs)
and [clock policy](src/clock.rs)
serve the [native mailbox adapter](../../platform/bcm2712/vc_mailbox.cpp). Single tags, framebuffer negotiation,
display selection and caller-built frames use the same [Rust property channel](../platform-mailbox-channel/README.md)
as the RTC driver. The [startup archive](../kernel-runtime/README.md) contains the sole [channel](src/ffi.rs).
The native caller passes that channel and specifies whether this thread already owns its lock. The standalone
archive remains available for independent builds.

Display count and ID queries require a complete reply with exactly one payload word. Clock and EDID replies
have separate length and identity rules. Ordinary single tags and framebuffer attempts still expose partial
replies to diagnostics. Display blanking holds the selection lock through the attempt to restore display zero,
including after a failed select or blank.

The indexed [display settings read](../driver-display/src/modes/hvs.rs) uses a 64-byte value buffer and a zero request length.
Rust checks the frame, payload length and echoed display index before publishing any of the six fields.
The [board MAC request](../platform-mailbox-channel/src/property.rs) keeps the response status even on failure.
The [keystore](../kernel-keystore/src/board.rs) requires both serial words. General VideoCore commands
use the [shared channel](../platform-mailbox-channel/README.md).

The [startup probe and telemetry snapshot](src/telemetry.rs) take the lock separately for each property.
A failed boot read leaves an existing revision or frequency limit intact. Missing live readings stay zero.
The fan, sensors and thermal watchdog use a valid AVS monitor sample first, while startup and telemetry
always request the firmware temperature. Only the native watchdog thread publishes thermal changes under
the mailbox lock. The [clock request](../platform-mailbox-channel/src/clock.rs) also handles locked governor
calls. It checks display
clock identities and replies before returning an acknowledged rate to the caller.

The [decoder handoff](src/ffi/hevc.rs) replaces the HEVC path in `vc_mailbox.cpp` and the APB constants in
`identity_guard.hpp` at `0e48919d`. It claims both clocks under the mailbox lock before checking the board and
thermal state and mapping the registers. The [clock request](src/decoder.rs) checks health, requests the
maximum HEVC rate and keeps the ISP at its initial rate.
Each clock must report an enabled state and a nonzero measured frequency before the final state and
thermal checks. Only then does Rust read the version word and hand the mapping to the
[native engine](../../drivers/video/hevc_engine.cpp), which still checks ISP inactivity. The logger receives
partial observations even on failure. The claim remains in place for this boot. Clock changes and thermal
transitions still need verification on the Pi.

The [Rust workloads](src/tests.rs) exercise the same fixed encoders, firmware reply checks, clock requests and
temperature transitions used by the driver. They replace the [mailbox and display property fixtures at
7c4949aa](https://github.com/nikhil-pandey/pectin/tree/7c4949aa/tests/drivers). Scripted replies enter through
Rust closures. The production channel still owns DMA synchronization, interrupts and timeouts. The driver supplies
the output addresses and the channel lock state. Firmware behavior remains open for the
[final Pi pass](../../docs/rust-migration.md#final-pi-verification).
