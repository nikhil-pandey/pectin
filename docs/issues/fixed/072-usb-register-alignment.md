# P072 · An unaligned xHCI register offset could reach the USB handoff

[Tracker](../README.md) / [Fixed](README.md) · USB · Inherited from C++ · Seen at `0f46335` · Fixed in `9986537`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Pending |

The [xHCI probe](../../../crates/driver-usb/src/handoff.rs) accepts a capability length from `0x20` through
`0x80`. The controller uses that length as the byte offset of `USBCMD`, with `USBSTS` four bytes later.
Both registers require aligned 32-bit accesses through [MmioRegion](../../../kernel/runtime/vma2_kpi.hpp).
The original [bring_up](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/usb/apple_usb.cpp) passed the offset to the handoff without
checking its alignment.

The native driver now skips a controller if either of the low two offset bits is set. It checks immediately
before constructing the controller, preserving the probe result and DWC3 settings. This also satisfies the
[Rust handoff’s register access contract](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/crates/driver-usb/src/ffi.rs). There is no evidence that
RP1 reports a malformed length. [P059](059-usb-capability-read.md) concerned the physical window used by
Apple’s PCI driver.

## Host verification

On December 27, 2026, a temporary Apple silicon probe on macOS 27.3 (26C62) ran `bring_up` with a simulated
first controller. It supplied xHCI version `0x0110`, DWC3 ID `0x5533250a`, one interrupter, runtime offset
`0x800` and 64-bit addressing. At `0f46335`, `CAPLENGTH = 0x21` caused a `USBCMD` read at offset `0x21`.
The mock recorded the request and returned all ones without dereferencing the address.

The probe tried all 256 possible length values. After the fix, the C++ reference and optimized Rust handoff agreed
with ASan and UBSan enabled on the C++ side.

| Length | Count | At `0f46335` | After the native check |
| --- | ---: | --- | --- |
| In range, unaligned | 72 | Unaligned command read | No unaligned accesses, command writes or interrupt routes |
| In range, aligned | 25 | Handoff succeeded | Two command reads, two command writes and one interrupt route each |
| Outside the range | 159 | Rejected | Rejected |

Both implementations kept the two DWC3 writes for each in-range length. The ARM64 object built with
production flags and synthetic kernel bindings branches to the next controller on a failed alignment check
before calling `pectin_usb_prepare_handoff`. The
[linked 26B131 driver](../../rust-migration.md#phase-15-usb-ethernet-and-bluetooth) retained that check.

The [controller](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/drivers/usb_controller_test.cpp) and [bridge](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/drivers/usb_bridge_test.cpp)
workloads passed for both implementations in optimized and native sanitizer builds. The controller workload
checks all 256 lengths at probe time. Only the temporary mock exercised `bring_up` directly.

The [controller](../../../crates/driver-usb/src/handoff/tests.rs) and
[bridge](../../../crates/driver-usb/src/bridge/tests.rs) workloads now run directly against Rust.
The earlier pass above predates this source move.

## Next check

On the 8 GB Pi 5, [capture a cold boot](../../../tests/pi/README.md#capture-the-first-boot). Verify both
RP1 controllers complete handoff, both `AppleUSBXHCIPCI` instances attach and input and storage work
across a restart.
