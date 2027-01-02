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

The [supertile calculation](src/lib.rs) moved from [V3D jobs](../graphics-v3d/src/job/render.rs) at
`ae766158`. Both that encoder and the [fixed Metal pass](../graphics-metal/src/fixed_pass.rs) call
`Grid::new` in Rust. Each dimension must fit the byte-sized frame coordinates. Try a square first,
then one extra row before increasing width. Keep the V3D budget at 255 and the fixed pass at 256.

The [Metal attachment planner](../graphics-metal/src/attachment.rs) and
[compiler pixel formats](../graphics-compiler/src/texture/format.rs) use the same 49 Metal render target mappings.
The planner checks tile-buffer resolve support against the V3D format. The compiler also uses the mapping for
shader keys and sampling.

[Shader bindings](src/binding.rs) select the depth or stencil plane within a Metal allocation. A depth view
halves the pitch of each active mip without moving the start of any level. A combined stencil view skips
the first half of the image, including the doubled row count for multisample storage. Unsupported stencil
texture kinds clear the binding handle. Metal and the compiler comparison archive use the same transforms.

The [transfer module](src/transfer.rs) builds raster and tiled surface descriptors and encodes V3D 7.1 TFU
requests. The caller supplies initialized buffer metadata separately. The encoder copies opaque buffer
pointers into descriptors without dereferencing them and returns synchronization counts with the request.
The [compiler](../graphics-compiler/src/shadow_ffi/transfer.rs), [compositor](../graphics-v3d/src/compositor.rs)
and [GPU diagnostic](../graphics-v3d/src/diagnostic.rs) share this encoder. Each records the counts on the
V3D backend that owns the buffers.

The same module defines the color and depth/stencil targets shared by the [Metal pass](../graphics-compiler/src/pass/targets.rs)
and [V3D job](../graphics-v3d/src/job/render.rs). Both retain their own attachment copies. The compiler updates
late store actions on both copies and keeps the resolve surface available for later changes.

Stencil dimensions are in sample pixels. Four samples double each dimension before layout. A zero dimension
returns pitch zero. Even a 1 × 1 stencil mip needs a full padded UIF S8 image. The pitch in bytes is rounded
up to 64 bytes. Combined depth and stencil images hold two equal halves, each large enough for the padded
stencil and at least four bytes per sample across the row. The [pass fixture](https://github.com/nikhil-pandey/pectin/blob/844f343917ed950db0ee229b1a8a35eac318ea21/tests/graphics/pass/parity.c) supplies synthetic geometry
to both implementations through the compiler's test-only archive.
