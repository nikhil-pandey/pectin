# P031 · Filtering accepted more than four texture coordinates

[Tracker](../README.md) / [Fixed](README.md) · Memory · Native correction · Landed in `518203b`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

The linear filtering helper at `8acf65d` wrote one entry per coordinate
into a fixed four-element array. The V3D builder only accepts up to four components. Reject wider inputs
before assembling the vector. The corrected C and Rust paths report the same failure for five components.

## How to verify

Confirm that five components are rejected before the builder runs and that the two-, three- and four-component
paths preserve the original channels.

## Code and checks

- [`mfcs_tmu.h`](https://github.com/nikhil-pandey/pectin/blob/f4c2102241bc7b5ffa1d71e93749c5acb64bc16b/graphics/compiler/mfcs_tmu.h)
- [`tmu.rs`](../../../crates/graphics-compiler/src/texture/tmu.rs)
- [`test_tmu_nir.c`](https://github.com/nikhil-pandey/pectin/blob/4f584496719239d68bc6c4fa3ec7067112b216d2/tests/graphics/test_tmu_nir.c)
