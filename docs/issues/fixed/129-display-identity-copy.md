# P129 · Keep connector identity copies out of x18

[Tracker](../README.md) / [Fixed](README.md) · Display · Found during timing selection · Fixed in `daa0e309`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

Adding the [mode search](../../../crates/driver-display/src/modes/reconnect.rs) changed the ARM64 compiler's
inlining decision for [connector polling](../../../crates/driver-display/src/hotplug/watch.rs). The draft
copied the 12-byte identity through a freestanding copy routine that wrote w18. This also changes x18, which
XNU reserves. The [object check](../../../kernel/interfaces/build.py) rejected the result.

The connector operation now inlines into its caller. This keeps the result in the caller's return path
and avoids that copy. Keep the instruction check in both diagnostic modes. Recheck compiler helpers when
the [register reservation flag](../open/082-reserved-register.md) changes.

## Verification

December 30, 2026 · Linux ARM64 · macOS 26B131 target. Both freestanding display builds at `daa0e309`
passed the register check. The original C++ comparison objects matched the previous build byte for byte.
Connection changes during a modeset remain part of the final reference board checks.
