# P133 · HDMI probe and mode change may share a DDC controller

[Tracker](../README.md) / [Open](README.md) · Display · Source review · Seen at `ab472389`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

On January 2, 2027, review of the macOS 26B131 target found that the single-monitor hot-plug loop calls
`hp_probe` before it acquires `DisplayChange`. The loop has a `DisplayWatchGuard`. A mode change from
`apply_digital_out_mode` takes `DisplayChange` and the HDMI programming lock but does not itself acquire
the watch guard's `g_dual_lock`. At this revision `probe_ddc` and `scdc_write` can both select the same
port's DDC controller. Each operation has a local copy of its mapping.

The reviewed paths do not establish whether another caller or the hardware serializes those transactions.
Overlapping transfers could cause a missed monitor response or an unsuccessful link configuration.
No failure has been reproduced. The port preserves the existing order.

## Next check

Trace both call paths for a shared lock before changing the code. During final Pi verification, record the
port and start and end times of EDID probes and SCDC writes while switching between modes on one display.
Check for overlapping transactions on the same controller and correlate any failures with connection state.

## Code and checks

- [Hot-plug watcher and digital output changes](../../../drivers/display/display_bcm2712.cpp)
- [DDC register windows](../../../crates/driver-display/src/edid_ffi.rs)
- [HDMI register access](../../../crates/driver-display/src/link_ffi/mmio.rs)
- [Original HDMI link programming](https://github.com/nikhil-pandey/pectin/blob/4f471a1f5e98ead59c5d0035261435e8eb3f17f2/drivers/display/hdmi_kms_bcm2712.cpp)
