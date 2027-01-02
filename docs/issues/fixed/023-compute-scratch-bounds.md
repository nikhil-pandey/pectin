# P023 · Compute uploads could wrap past the scratch buffer

[Tracker](../README.md) / [Fixed](README.md) · Memory · Native correction · Landed in `c4ebfd5`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Calculated | Host only |

At `dc83be0`, the dispatch check added a 32-bit upload length to the scratch
cursor before testing capacity. A bounded arithmetic comparison showed that this sum could wrap and
accept more than the remaining space. Compare the length with the remaining capacity before copying.
At the initial aligned cursor both checks accept 60,928 bytes and reject 60,929. No oversized copy ran.

## How to verify

Compare lengths at the remaining capacity, one byte above it and near the 32-bit limit. A rejected length
must leave the cursor unchanged. No large allocation is necessary.

## Code and checks

- [`compiler.rs`](../../../crates/graphics-compiler/src/compiler.rs)
- [`parity.c`](https://github.com/nikhil-pandey/pectin/blob/844f343917ed950db0ee229b1a8a35eac318ea21/tests/graphics/dispatch/parity.c)
- [`mfcs.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c)
