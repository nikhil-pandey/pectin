# P059 · Pi 5 panics while reading USB controller capabilities

[Tracker](../README.md) / [Open](README.md) · USB startup · Origin unknown · Seen at `67db4c3`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Confirmed on 4 GB, 8 GB pending |

On December 27, 2026, a 4 GB Raspberry Pi 5 booted the [Mac-verified runtime](../../rust-migration.md#apple-silicon-host-verification)
for macOS 27.2.1 (26B131) from the built-in SD reader. Both attempts used the same verified 32 GB card, verbose
UART10 logging and HDMI. Firmware reported a 3 A supply. The first boot had a GL.iNet Comet connected over USB.
The second boot had its USB data cable disconnected. Both reached Darwin and reported both RP1 controllers ready.
Neither log showed a successful root mount.

CPU 2 on the first boot and CPU 1 on the second took a kernel data abort at `ml_io_read+0x114` with
`ESR 0x96000007`. The zero-slide 26B131 symbols identify the same call sequence on both boots.
`AppleUSBXHCI::start` called `getNextCapability`, which reached `AppleUSBXHCIPCI::regRead32` and
`ml_io_read32`. The Comet USB connection is unnecessary to reproduce the panic. No native comparison has
established whether the migration changed this behavior.

A third trial used [pctl](../../../tools/lab/README.md) to deploy the kernel built at `2685fa3` and request
one Pectin boot from Linux. The Pi loaded the alternate kernel from the same SD card. CPU 2 reported the same
faulting instruction, syndrome and USB call sequence. The fault address ended in `0x027c` on this run and
`0x0034` on both earlier runs. These are low address bits, not verified offsets into a controller's registers.

## Next check

Compare the PCI register mapping used by Apple's driver with the controller and range selected during Pectin's
handoff. Identify the controller, mapped length and requested capability offset at the failed read. Repeat on the
8 GB reference board with the same image when available. Check for successful controller startup, root mount
and working USB input before closing this issue.

## Code and checks

- [Controller handoff](../../../drivers/usb/apple_usb.cpp) and [PCI configuration](../../../drivers/usb/apple_usb_bridge.hpp)
- [Device tree ranges](../../../platform/device-tree/usb_bridge.py) and [Pi bring-up](../../../tests/pi/README.md)
