# P134 · A hot-plug reset may overlap desktop placement

[Tracker](../README.md) / [Open](README.md) · Display · Source review · Seen at `143a8a5f`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

On January 2, 2027, a Linux ARM64 source review for macOS 26B131 traced the two writers of the
desktop rectangle during an HDMI reconnect. At `143a8a5f`, `hp_switch_fb` clears `hvs_cursor_ready`,
releases `fb_lock` and calls `hvs_cursor_init`. After finding a matching channel, that function clears
`d.desktop_area` before it takes `fb_lock` to publish the new cursor list.

Selector 5 (`SwapSubmit`) can call `place_desktop` with the client lock held. It reads and updates
`d.desktop_area` under `fb_lock` even when the cursor is offline. The hot-plug thread's `DisplayChange`
guard does not cover this path. If the two operations overlap, the reset could discard a new placement
or race with the rectangle copy. A desktop with underscan or borders could appear at the wrong size.

At `34eecb81` the native caller passes a local rectangle to Rust and retains the same lock order. The
review found no common lock for the two writes. No concurrent calls or visible failure were reproduced.

## Next check

Establish whether WindowServer or IOKit prevents swaps during a firmware framebuffer switch. During
the final Pi pass, trace the framebuffer generation, lock intervals, cursor readiness and rectangle on
each path while reconnecting a display with underscan enabled. Check whether a new swap overlaps the
reset and whether the first published list uses the placement for the new generation.

## Code and checks

- [Hot-plug switch, cursor initialization and swap submission](../../../drivers/display/display_bcm2712.cpp)
- [Desktop placement](../../../crates/driver-display/src/scanout/submission.rs)
- [Existing underscan and cursor cases](../../../crates/driver-display/src/scanout/tests/planes.rs)
