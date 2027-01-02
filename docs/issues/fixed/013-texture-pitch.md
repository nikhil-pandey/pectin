# P013 · Raster textures avoid an unnecessary layout callback

[Tracker](../README.md) / [Fixed](README.md) · Performance · Rust port · Landed in `72ea412`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Partial | Pending |

At `dc4d313` both native parameter callbacks returned the stored raster pitch for formats other than Stencil8.
Rust selects the layout before crossing the native boundary. Only Stencil8 invokes the layout callback. Other
formats read the pitch directly. This removes a callback on that path.

The [compiler comparison](../../rust-migration.md#compiler-verification-evidence) matched 67,312 byte spans and
4,096 compute and render parameter pairs. Mip cache, concurrent passes, argument buffers, depth and stencil, and
131 shared jobs passed offline. The output is verified. No change in CPU time, frame rate or latency was measured.

## Pending verification

Use the same raster-heavy draw and compute workloads on the Pi with a Stencil8 control. Record callback counts
and parameter setup time separately with identical build settings. Report any measured change with run-to-run variation.

## Code and checks

- [`params.rs`](../../../crates/graphics-compiler/src/pass/params.rs)
- [`pass_ffi.rs`](../../../crates/graphics-compiler/src/pass_ffi.rs)
- [`mfcs.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c)
