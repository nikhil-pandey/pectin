# P117 · A seventeenth Metal signal can run before commit

[Tracker](../README.md) / [Open](README.md) · Metal · Inherited · Seen at `a1a976a`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

An immediate command buffer holds up to 16 event signals until commit. With all slots occupied,
`encodeSignalEvent:value:` publishes the next signal immediately. A client relying on completion to
recycle memory could reuse a buffer while it is still needed. Recorded command buffers take a separate path.

## Next check

Encode 16 and then 17 signals on distinct local events in one immediate buffer. Inspect each value before
and after commit. Repeat with shared events and a deferred buffer. Check when the consumer reuses memory.

## Code and checks

December 30, 2026 · Linux ARM64 · 26B131 target. At `34a6d31` and `a1a976a` the
[device](../../../graphics/metal/device.m) checked `_sigCount >= 16`. At `5dd277d` the
[Rust decision](../../../crates/graphics-metal/src/recording.rs) preserves this behavior.
Source review only. No early reuse was observed in a running application.
