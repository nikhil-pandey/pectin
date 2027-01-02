# P066 · Boot layout excludes 1,097 MiB from XNU

[Tracker](../README.md) / [Open](README.md) · Memory · Predates the Rust migration · Seen at `936d255`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | 4 GB verified, 8 GB pending |

On the 4 GB Pi 5, macOS reports 4,096 MiB installed but manages only 2,999 MiB. The difference is present at
boot. The open question is how much of the excluded RAM Pectin can safely return to XNU.

The [packer](../../../kernel/pack.py) starts managed memory at `0x42f04000`. Stage 1 subtracts `0x44000000`
(1,088 MiB) from the detected RAM size, then reserves 8 MiB for a fallback framebuffer and 1 MiB for the panic
log. The fixed subtraction exceeds the start address by 16.984375 MiB, leaving that much space at the top.
The same start and subtraction were present in `967b21c`, which reserved 4 MiB for the fallback framebuffer.

## Verification on December 27, 2026

On a 4 GB Pi 5 Model B Rev 1.0 booted from SD with HDMI, the [P059](../fixed/059-usb-capability-read.md)
image for macOS 27.2.1 (26B131) produced the following layout. The packed boot arguments and live
`/memory/reg` agreed on the base and size. `hw.memsize` reported 4,294,967,296 bytes. One `top` sample
showed 2,877 MiB used and 122 MiB unused. End addresses below are exclusive.

| Start | End | MiB | Use |
| --- | --- | ---: | --- |
| `0x00000000` | `0x40000000` | 1,024 | Low RAM excluded as a whole |
| `0x40000000` | `0x42f04000` | 47.015625 | Resident EL2, radio firmware and gaps |
| `0x42f04000` | `0xfe604000` | 2,999 | XNU-managed memory |
| `0xfe604000` | `0xfe704000` | 1 | Panic log, confirmed by `/pram/reg` |
| `0xfe704000` | `0xfef04000` | 8 | Fallback framebuffer |
| `0xfef04000` | `0x100000000` | 16.984375 | No allocation identified in the packer |

Linux recovery on this board included `0x00080000` through `0x3fbfffff` in a RAM bank. The macOS boot has
different requirements. The live firmware tree was at `0x2efec300` and UART placed the startup framebuffer
at `0x3f400000`. The [mailbox](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) and
[V3D](../../../drivers/gpu/v3d71_hw.cpp) also use low RAM for a 4 KiB mailbox buffer, a 4 KiB scratch page
and a 4 MiB GPU page table. Both desktop framebuffers were inside managed RAM.

## Next check

1. On 4 GB and 8 GB boards, capture firmware memory banks, reservations and framebuffer extents on the
   same boot as the XNU measurements. Repeat with HDMI connected and headless. Separate temporary image
   staging from regions that remain live. Check the upper gap independently.
2. Compare the result with the [EL2 entry addresses](../../../crates/kernel-el2/src/resident.rs),
   [secondary CPU handoff](../../../crates/kernel-el2/src/hardware.rs) and
   [EL1 RAM bounds](../../../crates/kernel-el1/src/memory.rs). Increasing the size by 1 GiB at the current
   base would run past installed RAM.
3. For a candidate layout, account for every excluded range and verify that XNU gains the expected pages
   without overlapping live reservations. Run the [Pi checks](../../../tests/pi/README.md) for CPU startup,
   graphics, radios and storage under memory pressure. Compare swap traffic under matched workloads before
   attributing any performance or thermal effect to this layout.
