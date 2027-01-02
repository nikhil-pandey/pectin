# P081 · Bound Metal blit ranges before computing addresses

[Tracker](../README.md) / [Fixed](README.md) · Metal · Seen at `a97cc21` · Fixed in `7298e20`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

The buffer blits in [device.m](../../../graphics/metal/device.m) formed a byte extent from row and plane
strides before comparing it with the remaining buffer. An unsigned intermediate can wrap. The explicit
`rvCopyTexture` path also added level and slice counts to their starting positions before validation.
A level must be in range before the driver shifts a dimension or indexes the mip chain.

The [Rust planner](../../../crates/graphics-metal/src/transfer.rs) now checks row and plane products and sums
and verifies each count against the space remaining after the start. It bounds the volume depth shift before
checking the level, preserving the earlier depth error when both are invalid. The original comparison branch
remains available.

## Verification on December 28, 2026

On Apple silicon both planners passed [3,360 texture boxes](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/graphics/test_transfer.c) and all
34 [Metal host checks](../../../tests/metal.sh). After the correction all 259 trace entries still matched
across seven workloads. The specific overflow cases were identified by inspection. The offline blit checks
exercise refusals and unchanged destinations. Verify successful copies, mip selection and synchronization
in both directions on the reference Pi with the signed plug-in.
