# P126 · Keep Bluetooth replies out of a copy that uses x18

[Tracker](../README.md) / [Fixed](README.md) · Build · Found during the Bluetooth port · Fixed in `9929916`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

The first ARM64 build of the [Bluetooth command receiver](../../../crates/driver-bluetooth/src/boot.rs)
used a freestanding copy routine that touched w18. Writes to w18 also change x18, which XNU reserves.
The [driver object check](../../../kernel/interfaces/build.py) rejected the draft. The committed receiver
drains the entire H4 event, storing only the prefix that fits the 16- or 32-byte scratch buffer.
The version reader uses twelve bytes only after a matching successful completion of sufficient length.

## Verification

December 30, 2026 · Linux ARM64 · 26B131 target. Both synthetic links passed the reserved-register and
unresolved-symbol checks at `9929916`. Keep checking the actual instructions while
[P082](../open/082-reserved-register.md) remains open. Controller behavior still needs a cold boot.
