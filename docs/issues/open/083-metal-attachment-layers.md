# P083 · Metal attachment layer count can wrap

[Tracker](../README.md) / [Open](README.md) · Metal · Seen at `1c256e0`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

The application render encoder in [device.m](../../../graphics/metal/device.m) checks the first image of an
attachment, then adds the requested `renderTargetArrayLength` to that index. Both operands are `NSUInteger`.
The sum can wrap before the comparison with the number of available slices or depth planes. For example,
the first image at index one plus `NSUIntegerMax` layers gives zero. The
[Rust image selector](../../../crates/graphics-metal/src/attachment.rs) preserves this comparison for parity.

The encoder separately narrows the layer count to 32 bits for `mfrp_pass_desc`. The
[pass validator](../../../crates/graphics-compiler/src/pass.rs) rejects counts above 256, including the narrowed
value in this example. The inspection establishes an incorrect early range decision. Whether Metal delivers
such a count to the plug-in and which error reaches an application remain unverified.

## Next check

Check which layer counts survive a descriptor round trip on the target build. Compare the first refusal for
valid, one-past-end and overflowing ranges. Check the count against the remaining images after validating the
first image and before narrowing to the pass field. Preserve the ordering of image, mip and layer errors.
Rerun the [layered workload](../../../tests/metal/lay_host_test.m) and verify array, cube and 3D passes on the Pi.
