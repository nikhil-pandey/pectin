# P097 · A large vertex start can select the first attribute

[Tracker](../README.md) / [Open](README.md) · Metal · Inherited from C · Seen at `3f22b00`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

In the WindowServer draw path, `_rvDraw` computes the byte offset of a per-vertex attribute before asking
`rv_fetch_attr` to decode it. On a 64-bit host the unsigned product of the vertex index and stride can wrap to
zero. The subsequent pointer comparison accepts the first record. The Rust decoder introduced in `f949cad`
receives the same pointer and cannot recover the original index.

## Host verification

On December 29, 2026, a Linux ARM64 probe (kernel 6.6.164.1-1.azl3) ran the offset calculation from `3f22b00`
with one 16-byte Float4 record, per-vertex step, stride 16, attribute offset zero and first vertex of the draw.
The probe compared the old C decoder with the Rust device archive and checked the same inputs with
`pectin_metal_record`.

| Vertex start | Calculated byte offset | C and Rust attribute result | Checked record |
| ---: | ---: | --- | --- |
| 0 | 0 | Accepted (1, 2, 3, 4) | Accepted |
| 2⁶⁰ | 0 | Accepted (1, 2, 3, 4) | Rejected |

The large index should fail the range check. The probe isolates the calculation and fetch. It does not establish
whether WindowServer issues such a draw on a device.

## Next check

Check the record offset and format width before forming the attribute pointer. Repeat both cases above and
verify that a constant attribute still selects element zero and a rejected position still skips the vertex.

## Code and checks

- [WindowServer draw and attribute fetch](../../../graphics/metal/device.m)
- [Metal attribute decoder](../../../crates/graphics-metal/src/vertex_ffi.rs)
- [Checked record offset](../../../crates/graphics-metal/src/encoder_ffi.rs)
