# P132 · Parse the power-button boot mode before reading its value

[Tracker](../README.md) / [Fixed](README.md) · Power · Fixed at `ca819eae`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

On January 2, 2027, review of the [button startup code](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/power/pwrbtn_bcm2712.cpp) for
26B131 found that `start` passes the result of parsing `pi5_pwrbtn` and the value of `arg` in the same call.
C++ permits evaluating the value before the parser writes through `&arg`. A compiler that chooses this order
could pass the default mode to [Rust](../../../crates/driver-power/src/button.rs) even when the user disabled
the button.

The Linux ARM64 cross-build loaded the value after parsing. Removing the C++ forwarding wrapper produced
an identical object in both diagnostic modes. No incorrect mode was observed.

## Correction and verification

The [Rust service](../../../crates/driver-power/src/button_service.rs) reads `pi5_pwrbtn` into a local
integer and returns both the status and the updated value before calling `parse_mode`. The disabled path
returns before reading the timing arguments, mapping GPIO or querying firmware. This preserves the observed
ARM64 behavior and removes the dependence on C++ argument evaluation order.

Both synthetic driver profiles linked. The existing [mode cases](../../../crates/driver-power/src/button/tests.rs)
compiled without execution. Confirm default, disabled and observe modes on the reference Pi during the final pass.
