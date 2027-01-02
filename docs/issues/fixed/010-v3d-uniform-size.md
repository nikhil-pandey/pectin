# P010 · V3D uniform storage could wrap during sizing

[Tracker](../README.md) / [Fixed](README.md) · Memory · Rust port · Landed in `ca71b5d`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Calculated | Host only |

At `423e26b`, compute job setup multiplied a uniform count by four and rounded the result in 32 bits. For
example, a count of `0x40000000` produced a zero byte count. The Rust planner checks that the rounded size still
holds all uniforms and that adding the 2,048 state bytes fits.

This is a size calculation for an extreme count. No oversized allocation ran and no ordinary shader failure was observed.

## How to verify

Check the first unrepresentable count and the last valid aligned size with the existing compute planner.
Confirm rejection before allocation and unchanged job descriptions for valid inputs.

## Code and checks

- [`compute.rs`](../../../crates/graphics-v3d/src/compute.rs)
- [Rust compute workload](../../../crates/graphics-v3d/src/device_test/compute.rs)
