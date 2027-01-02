# P039 · A zero threadgroup axis could cause division by zero

[Tracker](../README.md) / [Fixed](README.md) · Correctness · Rust port · Landed in `897cf8d`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Host only |

At `0ba96e3`, a direct `mfcs_dispatch` call with a zero axis in `tpg` can divide
by zero in group planning. Reject that invalid plan before division. The Metal caller in `device.m` already
normalizes zero dimensions to one. A zero number of groups still succeeds without submitting work.

## How to verify

Pass zero in each local dimension directly to the planner and check rejection. Separately verify that zero
group counts with a valid local size submit no work and still succeed.

## Code and checks

- [`compiler.rs`](../../../crates/graphics-compiler/src/compiler.rs)
- [`mfcs.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c)
- [`parity.c`](https://github.com/nikhil-pandey/pectin/blob/844f343917ed950db0ee229b1a8a35eac318ea21/tests/graphics/dispatch/parity.c)
