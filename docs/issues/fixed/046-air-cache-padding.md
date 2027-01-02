# P046 · AIR cache headers contained uninitialized padding

[Tracker](../README.md) / [Fixed](README.md) · Memory · Native correction · Landed in `b17c658`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `ab88ef7`, Clang 18 at `-O2` left offsets 12 through 15 of `rp_disk_pair`
uninitialized in `rp_disk_write`. The Rust cache requires initialized bytes for its input slice. The C producer
now writes a zero word in that gap and copies the initialized stage records byte for byte. The header remains
1,424 bytes with stage offsets 16 and 720. Existing records remain readable.

### Resource entries in the stage records

On December 30, 2026, the template port exposed a second source of uninitialized bytes in the same
cache format. The [translator](../../../crates/graphics-air/src/llvm/translate.rs) clears all 704 bytes
of each stage. At `3b4a9627` the [resource slot writer](../../../crates/graphics-air/src/air2nir/pointer/offset.rs)
then assigned a whole eight-byte record. On Linux ARM64, unoptimized Rust 1.100.0 LLVM output showed a
temporary with stores covering bytes 0–6 followed by an eight-byte copy. The byte at offset 7 could lose
its initialized value. The [cache writer](../../../crates/graphics-v3d/src/shader/ffi.rs) requires
every input byte to be initialized.

The writer now assigns each field in place. Default and all-feature LLVM output showed direct stores
at offsets 0, 4, 5 and 6, preserving the cleared final byte. The stage and pair layouts are unchanged.
This evidence covers generated code. An output comparison with argument-buffer textures and samplers
is still pending.

## How to verify

Serialize the same pair twice under optimization. Inspect bytes 12 through 15 and the stage offsets, check
byte-for-byte stability and verify the reader still accepts records written before the fix.

## Code and checks

- [`mfcs.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c)
- [`templates.rs`](../../../crates/graphics-compiler/src/render/templates.rs)
- [`render_ffi.rs`](../../../crates/graphics-compiler/src/render_ffi.rs)
