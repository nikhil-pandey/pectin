# P130 · An HDR white update may overlap a mode request

[Tracker](../README.md) / [Open](README.md) · Display · Seen at `34a6d31`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

In the [display driver](../../../drivers/display/display_bcm2712.cpp), selector 68 can set the SDR
white level on an HDR output. Its `set_hdr_white` holds `fb_lock` while writing `d.fb.hdr_white`.
Selector 23 calls `apply_digital_out_mode`, which can read that field without `fb_lock` when deciding
whether a color change requires a modeset. Selector 68 does not acquire selector 23's `DisplayChange`.
If the system permits concurrent calls, those accesses could race. The setter changes one nonzero value
to another, so the boolean HDR decision alone may not expose the overlap.

On December 30, 2026, review of the Linux ARM64 build for 26B131 found the same access pattern before
and after `116833df`. The adapter passes a boolean to [Rust](../../../crates/driver-display/src/modes/selection.rs).
It retains the existing read condition and ordering. No overlapping calls or display failures were observed
in this build-only review.

## Next check

Establish whether IOKit serializes these calls across clients. During the final Pi pass, trace mode
requests and changes to the white level on the same active HDR display. If the calls can overlap,
verify the lock order and guard the read without holding the framebuffer lock across a modeset.
