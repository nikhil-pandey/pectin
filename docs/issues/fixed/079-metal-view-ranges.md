# P079 · Validate texture view ranges before computing offsets

[Tracker](../README.md) / [Fixed](README.md) · Metal · Seen at `da19de3` · Fixed in `2f3b252`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

The original `rvViewWithPixelFormat:…` in [device.m](../../../graphics/metal/device.m) added the location and
length of a requested level or slice range before checking the result against the parent. The unsigned sum can
wrap. A view must fit its parent before the driver can select a root level or form a storage pointer.

The [Rust planner](../../../crates/graphics-metal/src/view.rs) checks that each count is nonzero and fits in
the space remaining after the start. It checks the absolute indices and byte arithmetic before returning a plan.
The native adapter still owns storage, retains and mapping.

## Verification

Both implementations passed the 34 Metal host checks. Traces of 25 existing view calls matched, including eight
refusals. The wrapping case was identified by inspection and lies outside those traces. Check valid nested views,
array slices and rejected requests with the signed plug-in on the reference Pi.
