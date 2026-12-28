# P046 · AIR cache headers contained uninitialized padding

[Tracker](../README.md) / [Fixed](README.md) · Memory · Native correction · Landed in `b17c658`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `ab88ef7`, Clang 18 at `-O2` left offsets 12 through 15 of `rp_disk_pair`
uninitialized in `rp_disk_write`. The Rust cache requires initialized bytes for its input slice. The C producer
now writes a zero word in that gap and copies the initialized stage records byte for byte. The header remains
1,424 bytes with stage offsets 16 and 720. Existing records remain readable.

## How to verify

Serialize the same pair twice under optimization. Inspect bytes 12 through 15 and the stage offsets, check
byte-for-byte stability and verify the reader still accepts records written before the fix.

## Code and checks

- [`mfcs.c`](../../../graphics/compiler/mfcs.c)
- [`templates.rs`](../../../crates/graphics-compiler/src/render/templates.rs)
- [`render_ffi.rs`](../../../crates/graphics-compiler/src/render_ffi.rs)
