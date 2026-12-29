# V3D image layout

This [safe Rust library](src/lib.rs) shares UIF image geometry and stencil storage between the
[V3D job encoder](../graphics-v3d/src/job.rs), [Metal allocator](../graphics-metal/src/texture.rs) and
[render pass compiler](../graphics-compiler/src/pass.rs). It uses `no_std` and exports no native symbols.
Compiling it separately lets both Metal slices and the hosted compiler use the same arithmetic without linking
the V3D device, its panic handler or the GPU diagnostic.

[Image layout](src/image.rs) converts texels to format blocks before calculating the UIF pitch and padded height.
It also supplies format sizes, render target blend support and the mip chain shared by the compiler and job encoder.
Block sizes are 1, 2, 4, 8 or 16 bytes. Each microtile holds 64 bytes. Rounding functions require a positive
unit. Size queries use the original unsigned 32-bit rounding and wrapping rules.

Stencil dimensions are in sample pixels. Four samples double each dimension before layout. A zero dimension
returns pitch zero. Even a 1 × 1 stencil mip needs a full padded UIF S8 image. The pitch in bytes is rounded
up to 64 bytes. Combined depth and stencil images hold two equal halves, each large enough for the padded
stencil and at least four bytes per sample across the row. The [pass fixture](../../tests/graphics/pass/parity.c) supplies synthetic geometry
to both implementations through the compiler's test-only archive.
