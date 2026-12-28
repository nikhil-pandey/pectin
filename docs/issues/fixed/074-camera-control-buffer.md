# P074 · Initialize the camera control transfer buffer

[Tracker](../README.md) / [Fixed](README.md) · Camera · Seen at `fa7c578` · Fixed in `909e3a9`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

On December 27, 2026, review of the 26B131 [UVC bridge](../../../drivers/camera/cam_uvc_bridge.cpp)
found that a short OUT request could leave part of the 256-byte EP0 buffer uninitialized. IN requests
also pass that storage to the handler. The [Rust adapter](../../../crates/driver-camera/src/ffi.rs)
borrows all 256 bytes, so each byte must have a defined value on entry.

The bridge zero-initializes the array before reading the descriptor. The request length, copy limit,
completion status and lock scope are unchanged. Both [camera workloads](../../../tests/drivers/run_cam_tests.sh)
passed on Apple silicon. They do not simulate a short IOMemoryDescriptor read.

## Next check

On the reference board, enumerate the camera, change its capture format, adjust exposure and stream video.
Check short control transfers at the descriptor boundary and verify the completion lengths.
