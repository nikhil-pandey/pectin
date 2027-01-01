# BCM2712 display driver

This crate supplies monitor discovery, timing selection, HDMI link programming and scanout decisions to the
[display driver](../../drivers/display/). The native owners retain the display and HDMI locks, mappings, barriers,
framebuffer storage and IOKit lifetimes.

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
