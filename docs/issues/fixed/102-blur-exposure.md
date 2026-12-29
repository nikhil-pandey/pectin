# P102 · Check the offset before reading blur exposure

[Tracker](../README.md) / [Fixed](README.md) · Metal · Inherited from C · Seen at `cf2a955` · Fixed in `4d2a62c`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Pending |

Both blur variants in [the Metal encoder](../../../graphics/metal/device.m) read a two-byte exposure from
fragment slot 6. A complete inline value takes precedence. Otherwise the encoder must check the bound
buffer before calculating a pointer. The previous check added the field size to an unsigned offset.
That sum could wrap, allowing the encoder to form a pointer outside the buffer.

At `4d2a62c`, the encoder checks that the offset is within the binding before subtracting it from the
length. The [Rust decoder](../../../crates/graphics-metal/src/blur_ffi.rs) reads only a complete half.
Missing and short bindings still select exposure 1.0. The native comparison remains at its original path.

## Host verification

On December 29, 2026, an ARM64 Linux replay of both retained branches reported pointer overflow under
UndefinedBehaviorSanitizer at the two largest unsigned offsets. All 140 malformed cases used the default
exposure with the corrected adapter. The old and new paths agreed for 1,122 complete and 1,818 short
bindings with offsets where the original calculation was defined.

## Pending verification

Check ordinary and variable blur with inline and bound exposure on the reference Pi during the final
WindowServer pass.
