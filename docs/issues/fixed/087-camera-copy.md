# P087 · Keep camera UVC copies from using x18

[Tracker](../README.md) / [Fixed](README.md) · Build · Seen during changes based on `6f1fdb0` · Fixed in `746b260`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

Restricting nine [camera exports](../../../crates/driver-camera/src/ffi.rs) to hosted builds changed the code
generated for the kernel. The [ARM64 driver check](../../../kernel/interfaces/build.py) rejected
`ldrb w18, [x16, #0x2]` in `driver_camera.o` because XNU reserves x18. The compiler turned two variable-length
copies into calls to the freestanding `memcpy`, which used w18 in three instructions. The calls came from
`Request::reply` for USB control responses and `pectin_camera_bulk` for video packets.

Both paths now use [`copy_payload`](../../../crates/driver-camera/src/uvc.rs), a separate bounded byte loop.
Control replies still respect the requested length and the available buffer. Bulk transfers still reserve
12 bytes for the UVC header and copy only the frame bytes that fit in the current packet.
Keep checking generated instructions while [P082](../open/082-reserved-register.md) remains open.

## Verification

On December 28, 2026, the full 26B131 and synthetic driver builds at `53dfe21` passed `check_rust_object`
on Apple silicon running macOS 27.3 (26C62). Both camera objects retained the same 22 exports. Each contained
2,808 instructions, including the 48-byte copy helper. Neither contained `memcpy` or used x18.

The [camera workload](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/drivers/cam_rp1_host_test.cpp) passed against C++ and Rust in default,
release and native sanitizer builds. It checks control replies and reassembles two 460,800-byte frames using
65,536-byte and 5,120-byte transfers.
Live streaming and [DMA slot reuse](../open/076-camera-frame-ownership.md) still need verification on the Pi.
