# BCM2712 System Information

The [board driver](../../platform/bcm2712/sysinfo_pi5.cpp) lends the [VideoCore channel](../platform-mailbox-channel/)
to [Rust](src/firmware.rs) for each request. The channel takes and releases its own lock. Each reply is
parsed before returning to the native caller. Only the EEPROM configuration retains its terminating NUL in
the length passed to IORegistry.

MR5 supplies the JEDEC identifier. An unlisted manufacturer still has an ID and receives no guessed name.
Verbose reporting reads MR7 only after a successful MR6 and independently reads the MR8 density and width.
Only an unexpected, successfully returned register string is logged as malformed. The board revision
selects the [product and processor names](src/identity.rs) in one operation. The native driver supplies a zeroed
96-byte buffer. The [identity workload](src/identity/tests.rs) checks names, housing colors and chip
revisions directly in Rust.

Native code owns the registry entries and copies data into OSData. Verify the raw register replies,
bootloader configuration, firmware version and System Information properties on the reference Pi.
