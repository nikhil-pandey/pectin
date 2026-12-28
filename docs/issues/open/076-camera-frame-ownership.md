# P076 · Check capture slot ownership during camera conversion

[Tracker](../README.md) / [Open](README.md) · Camera · Inherited from C++ · Seen at `78de17a`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

On December 28, 2026, inspection of the [CSI capture ring](../../../drivers/camera/cam_rp1_csi.cpp) for 26B131
found a possible overlap. The interrupt handler advances through two buffers. `wait_completed_frame` releases
the interrupt lock before the [UVC bridge](../../../drivers/camera/cam_uvc_bridge.cpp) finishes converting the
returned frame. If conversion runs long enough, the controller could reuse that slot while it is still being read.
No torn frame has been observed.

The [Rust adapter](../../../crates/driver-camera/src/ffi.rs) at `0067f93` limits the input view to one conversion
and reads bytes with volatile loads. Neither action reserves a DMA slot or guarantees a consistent frame.

## Next check

On the 8 GB Pi 5, stream CAM0 at full and half resolution under load. Correlate slot, sequence number, DMA rearm
and conversion start and finish times. Determine when the controller can first write the same slot again.
Verify that each conversion finishes before that write. Record any overlap and check the output for mixed frames.
