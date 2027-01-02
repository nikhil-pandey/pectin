# BCM2712 board services

## Always-on GPIO

The [ACT LED](../driver-power/src/led_ffi.rs) and [SD rails](../driver-sdhci/src/ffi/start.rs) use the
[shared Bank 0 operations](src/aon.rs) from `platform/bcm2712/aon_gpio.cpp` at `594a223f`. Each driver links
the same GPIO implementation. SD uses `//crates/platform-bcm2712:aon`. ACT and Bluetooth share
`//crates/platform-bcm2712:startup` in the runtime archive. Only the power button and Wi-Fi still use
the [native D0 query](src/ffi.rs).

The [native interfaces](../../platform/bcm2712/aon_gpio.hpp) use two mappings at `0x107d517c00` and point
to the same lock slot. Startup initializes that slot before either client can write. Without a configured
LED or after an allocation failure, SD remains the sole writer and the slot stays null. Each masked update
takes the available lock for one read and one write. The native 32-bit accessors issue `dmb ld` after the
load, `dmb st` before the store and `dsb sy` before releasing the lock.

## System Information

[Board publication](src/sysinfo.rs) follows `platform/bcm2712/sysinfo_pi5.cpp` at `ee8f3c23`.
[Startup](../kernel-runtime/src/discovery.rs) publishes once after mailbox initialization. The live
IODeviceTree changes leave the boot tree's single CPU scheduling tier in place. Publication requires all
four CPU nodes before setting the Cortex-A76 cluster type and count. The chip revision comes from the
BCM2712 product register at `0x1001504004`. A missing `/chosen` entry stops the remaining updates.

The [firmware requests](src/firmware.rs) use the [VideoCore channel](../platform-mailbox-channel/README.md).
Each exchange acquires and releases its own lock. MR5 supplies the JEDEC identifier. The board maker in
the revision code can differ from the memory supplier. An unlisted manufacturer still has an ID and receives
no guessed name. Verbose reporting reads MR7 only after a successful MR6 and independently reads the MR8
density and width. Only a malformed, successfully returned register string triggers a diagnostic.

System Information reads the bootloader version from `system-firmware-version`. The VideoCore version appears
only in verbose diagnostics because XNU uses `firmware-version` for the OS loader.
[Registry writes](src/sysinfo/registry.rs) use NUL-terminated OSData, including the vendor field's 16-byte minimum and the
EEPROM configuration's final NUL. Each retained property object and registry entry is released after use.

The original `/chosen` policy reports shipping silicon for System Information unless `pectin_devfused=1`.
The boot tree's certificate and SEP fields remain unchanged. The driver samples the board revision before
all six original telemetry reads. It then publishes the housing color and
[product and processor names](src/identity.rs). The [identity workload](src/identity/tests.rs) checks names, housing colors and chip
revisions directly in Rust. Verify the raw register replies, bootloader configuration, firmware version
and System Information properties on the reference Pi.
