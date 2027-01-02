# Pectin camera driver

[Sensor probing and setup](src/sensor.rs) use the [polling I²C master](src/i2c.rs). The
[RP1 adapter](native/rp1.hpp) supplies the native controller callbacks and input clock in Hz. Initialization
and abort recovery both compute the standard and fast SCL counts with the
[shared timing library](../driver-i2c-timing/README.md) before programming the controller.
The [CSI driver](../../drivers/camera/cam_rp1_csi.cpp) owns MMIO mappings, interrupts and DMA buffers.
The [UVC bridge](../../drivers/camera/cam_uvc_bridge.cpp) owns USB requests and completion. Its YUY2 converters
read packed RAW10 groups by value because the capture ring remains under hardware control.

The [sensor operations](src/sensor.rs) follow Pectin's
[MIT-licensed CSI implementation](../../drivers/camera/cam_rp1_csi.cpp) at `1d9bf3dc`. Rust probes the five
[sensor records](src/sensor.rs) in order, checks for the optional lens controller and requests standby.
A failed standby write leaves the identification intact. Only IMX219 has a complete mode table. Rust selects
the first mode for an out-of-range index. The [CSI driver](../../drivers/camera/cam_rp1_csi.cpp) receives
immutable pointers to the selected records. Both tables and their strings have driver lifetime. The records
come from `drivers/camera/cam_rp1_regs.hpp` at `d1d7cff2`.
The twelve IMX219 tuning values retain their [Zephyr attribution](../../ACKNOWLEDGMENTS.md#camera) and
[Apache 2.0 license](../../third_party/licenses/zephyr.txt).

For exposure and analog gain, the [adapter](src/ffi.rs) borrows the port's I²C readiness flag under the driver
lock. A successful initialization sets it even if the following control write fails. Exposure uses 1,763 lines
for the frame length until a mode supplies one. The driver keeps power, pin multiplexing, clocks and barriers.

The [CSI capture path](src/capture.rs) computes the 64-byte-aligned stride and enforces the 16 MiB frame limit.
After native clock setup, Rust programs MIPICFG, releases the D-PHY into LP-11 and arms channel 0. A rejected
lane count or rate leaves the MIPICFG writes in place. If sensor startup fails, Rust idles the channel and
stops the PHY. Normal shutdown first attempts to stop the sensor. Even if that fails, Rust retires the channel,
masks interrupts, clears CSI status and stops the PHY. Sensor calls, barriers and stream publication stay under
the native driver lock.

On frame end or its acknowledgement Rust clears channel 0 status and asks the driver for the completed slot
after `dsb ld`. Rust selects the other slot, converts its physical address with the
[RP1 DMA mapping](../platform-pcie/src/lib.rs) and latches the address last. The driver issues `dsb sy` before
publishing the new indices and release-storing the sequence number. Neither path takes ownership of the DMA
buffer or prevents its reuse during conversion.

Stream startup uses the same frame selection as [EP0](src/uvc.rs) and resets the packet cursor, exposure
controller, CSI sequence and last frame time before allocating buffers. Reconfiguration leaves the color bar
counter intact. EP0 returns exposure in sensor lines and gain in units of 1/256 alongside the original USB
control values. The bridge applies them after releasing the slot lock.

The [frame pump](src/uvc/pump.rs) selects new frames, sets the CSI deadline and derives the 24 MHz timestamp
and USB frame number from separate uptime samples. The bridge copies settings under the slot lock, then waits
for CSI and converts the frame with the lock released. It reacquires the lock to publish the sequence and update
the current exposure controller or draw the next color bars. Sensor writes happen after unlock. The
[pump adapter](src/ffi/pump.rs) borrows each buffer only for the current operation. CSI waits and sensor writes
stay outside the callbacks because polling and sensor programming can themselves call Rust.

The [UVC descriptor builder](src/uvc/descriptors.rs) constructs the 229-byte template at compile time using the
wire format from `cam_uvc_proto.hpp` at `4d547ee`. The 720p and 360p YUY2 formats share frame
sizes and the 30 fps interval with [EP0 probe and commit](src/uvc.rs). [Slot initialization](src/ffi.rs)
installs the device, qualifier and configuration bytes in wire order, then sets the strings and product ID for
the camera port. Volatile byte stores preserve the original copy and avoid a
[freestanding copy using x18](../../docs/issues/fixed/087-camera-copy.md).

Run `bazelisk test //crates/driver-camera:tests` for the host workloads, Clippy and formatting.

- The [Rust register and image cases](src/tests.rs) check I²C timing, command words, byte order and recovery,
  sensor controls, D-PHY rates and six 16 × 8 RAW10 patches. YUY2 and both NV12 planes use fixed BT.601
  expectations from `cam_rp1_regs.hpp` at `3d37d761`. NV12 is test-only.
- The [UVC cases](src/uvc/tests.rs) walk the installed 201-byte configuration, exercise the EP0 state machine,
  reassemble two complete frames and check exposure and white balance across four scenes.
- The [sensor fixture](src/sensor/tests.rs) checks register writes, abort recovery, all five sensors and
  both IMX219 modes. It probes without the port's standby write and passes the first mode's layout to
  the simulated receiver to check D-PHY sequencing and CSI address latching.
- The [adapter cases](src/ffi/tests.rs) pass a null pointer, an invalid RAW10 width and a padded gray frame
  through the UVC converter. They check full-resolution YUY2 statistics, native strings and packed USB requests
  from `cam_rp1_host_test.cpp` at `542aa2db`. The [native bridge header](native/uvc.hpp) checks record layouts
  against the Rust adapter at compile time.

Verify sensor controls, streaming and
[CAM0 slot reuse](../../docs/issues/open/076-camera-frame-ownership.md) in the final Pi pass.
