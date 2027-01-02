# P034 · AIR texture lowering exceeded coordinate and texel limits

[Tracker](../README.md) / [Fixed](README.md) · Memory · Native correction · Landed in `eeec4e2`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `3e40a83`, adding a layer to four coordinates exceeded a four-element
stack array. Five-component store values and coordinates hit Mesa padding assertions. Debug validation
rejected a missing array dimension and null-texture results with 17 lanes or 24-bit elements. Reject
these shapes before appending a layer, padding a store, creating a zero texel or extracting a channel.
The original, corrected C and Rust translators matched across 7,658 invocations of 547 generated calls.
The corrected C and Rust paths also matched on 112 boundary comparisons.

## How to verify

Check array-layer insertion, mismatched coordinates, stores and null textures at the documented boundaries.
Compare the supported paths and run Mesa validation on the emitted graphs.

## Code and checks

- [`texture.rs`](../../../crates/graphics-air/src/air2nir/texture.rs)
- [`texture_parity.inc`](https://github.com/nikhil-pandey/pectin/blob/800585803f207126a06aea142f9aa0c46bccb38a/tests/graphics/reflect/texture_parity.inc)
