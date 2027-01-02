# BCM2712 display driver

This crate supplies monitor discovery, timing selection, HDMI link programming and scanout decisions to the
[display driver](../../drivers/display/). The native owners retain the display and HDMI locks, mappings, barriers,
framebuffer storage and IOKit lifetimes.

## Monitor and color workloads

The [DDC fixture](src/tests/ddc.rs) preserves the scripted reads, SCDC writes, register traces, byte guards,
rejected transfers and independent poll and time limits from `tests/drivers/monitor_controller_test.cpp` at
`064a5345`. The [EDID fixture](src/tests/edid.rs) carries over `edid_extension_test.cpp`, including both
DisplayID versions, all 2,048 malformed length, tag and version combinations, and the HDMI Forum count override.
It also checks the CTA metadata and the scan setting in IOAV word 19 from the HDR and scanout workloads.

The [hot-plug cases](src/tests/hotplug.rs) cover delayed detection, interrupted probes, monitor and port changes,
failed first EDID reads, add-on displays, unplugging and framebuffer retries. They use the monitor's own poll
interval and check the expected events and retry counts. The [native fixture](../../tests/drivers/hotplug_host_test.cpp)
checks boot image copies, firmware framebuffer descriptors, native swaps, mode and EDID records, and notification
rights. It also repeats the failed-read sequence on both connectors through the native monitor interface.

The [color checks](src/scanout/tests/hdr.rs) preserve the matrix, filter, contrast, InfoFrame and cursor cases
from `tests/drivers/hdr_test.cpp` at `064a5345`. The native hot-plug fixture compiles the
[EDID and DDC layout assertions](native/edid_modes.hpp) against the mailbox records. The KMS comparison still
uses the packet builder in [hdr.hpp](../../drivers/display/hdr.hpp).

## Scanout

The [display-list cases](src/scanout/tests/planes.rs) check desktop and cursor scaling, clipping and underscan
against the expected HVS words for both HDMI ports and both C0 and D0 silicon. The
[scanout cases](src/scanout/tests.rs) cover compositing, surface history across clock wrap, swap completion,
redraws and per-client color changes. They preserve the portable cases from `tests/drivers/scanout_host_test.cpp`
at `11621787`. The [Rust sampler](src/scanout.rs) replaces the HVS grids in `drivers/display/inverse_grid.hpp`
and `drivers/display/sampling_grid.hpp` at that revision.

The [native fixture](../../tests/drivers/scanout_host_test.cpp) checks wire offsets, input lengths, null buffers,
unchanged outputs on rejection, volatile cursor uploads, framebuffer writes, atomic counters and wait callbacks.

## HDMI transmitter

[Link synthesis](src/link.rs) chooses the divider, rate-manager count, word mode and drive profile.
[PHY programming](src/link/phy.rs) applies that plan on either connector. It follows
[the original sequence](../../drivers/display/phy_sequence.hpp) and
[the KMS caller](../../drivers/display/hdmi_kms_bcm2712.cpp) at `1082000a`. Both implementations use the same
nine PLL calibration words and [three lane profiles](../../drivers/display/output_signal.hpp).

The [native adapter](native/link_policy.hpp) lends the plan, constants and region callbacks for one locked call.
Shutdown passes no plan and clears the gates at offsets `0x04` and `0x00`, in that order. Startup clears them
before programming the PHY and rate manager. Rust checks the register windows, calibration span, repeated
destinations and 17,003 µs delay budget at compile time. The original
[C++ program validation](../../drivers/display/static_program.hpp) remains active for comparison.

At offset `0x190` the adapter checks that the mapping is still valid. Failure ends the sequence with the earlier
writes intact. On success Rust clears bit zero, waits 3 µs, then sets the bit using the same register snapshot.
It opens the gates 17 ms apart. The adapter performs every volatile access, barrier and wait under the HDMI lock.

The [KMS workload](../../tests/drivers/hdmi_kms_notify_test.cpp) builds with both the native reference and
`PECTIN_RUST_DISPLAY`. Its cases cover both ports, the three drive profiles and refresh changes. Execution and
comparison of the register traces remain pending. Defer live modesets, hot-plug and paired-output checks on
the 8 GB Pi 5 to the [final Pi pass](../../docs/rust-migration.md#final-pi-verification).
