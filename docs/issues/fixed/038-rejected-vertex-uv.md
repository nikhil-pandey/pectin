# P038 · Rejected vertices left texture coordinates uninitialized

[Tracker](../README.md) / [Fixed](README.md) · Memory · Native correction · Landed in `1298950`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

At `67b3fab`, the vertex loop in `graphics/metal/device.m` leaves texture
coordinates unwritten when an index is negative, an attribute fetch fails or projection rejects a vertex.
The compositor's `read_area` scans every first UV pair, including rejected slots. Initialize those two values
before the first rejection so neither implementation reads indeterminate floats. Keep the validity mask and the
original bounds algorithm. Valid vertices overwrite both values.

## Pending verification

Exercise rejected indices, failed fetches and failed projections in a real Metal draw on macOS on the Pi.
Check the resulting texture read bounds and that valid vertices render identically.

## Code and checks

- [`device.m`](../../../graphics/metal/device.m)
- [`mfws.h`](../../../graphics/compositor/mfws.h)
- [`vertex.rs`](../../../crates/graphics-compositor/src/vertex.rs)
