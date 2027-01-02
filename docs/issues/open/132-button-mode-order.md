# P132 · Power-button mode can read the default before parsing

[Tracker](../README.md) / [Open](README.md) · Power · Seen at `8b9bac3b`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

On January 2, 2027, review of the [button startup code](../../../drivers/power/pwrbtn_bcm2712.cpp) for
26B131 found that `start` passes the result of parsing `pi5_pwrbtn` and the value of `arg` in the same call.
C++ permits evaluating the value before the parser writes through `&arg`. A compiler that chooses this order
could pass the default mode to [Rust](../../../crates/driver-power/src/button.rs) even when the user disabled
the button.

The Linux ARM64 cross-build loaded the value after parsing. Removing the C++ forwarding wrapper produced
an identical object in both diagnostic modes. No incorrect mode was observed.

## Next check

Check the order in the release object generated on the build Mac. Evaluate the parser in its own statement
when migrating this caller. Retain the [mode cases](../../../crates/driver-power/src/button/tests.rs) and
verify default and disabled behavior on the reference board during final hardware checks.
