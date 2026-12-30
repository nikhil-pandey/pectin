# DA9091 real-time clock

The [clock policy](src/clock.rs) and [mailbox protocol](src/mailbox.rs) serve the
[IORTC adapter](../../drivers/rtc/rtc_bcm2712.cpp). Each eight-word frame goes directly to the
[shared VideoCore channel](../platform-mailbox-channel/README.md). The [native interface](native/rtc_policy.hpp)
lends that channel and a diagnostic callback. An unready mailbox at startup suppresses the register diagnostic.
After a failed exchange the logger sees any partial reply after the mailbox lock is released. The adapter owns
IORTC registration, the sysctls, clock readings and I/O Registry publication.

Each reading reports its raw seconds, whether the register was readable and whether its epoch is valid.
Only a readable sample updates the registry. Both a read failure and an invalid epoch return zero to IORTC.
The [battery report](src/battery.rs) supplies rounded voltages, presence and the startup message together.

The native clock lock protects the entire [calendar transaction](src/ffi.rs), including the initial sample and
the DA9091 alarm register used to preserve the clock's start across boots. An existing alarm takes precedence.
After calendar registration, IORTC writes adjust the offset and sysctl writes convert it back to calendar time.
An unrepresentable conversion keeps the requested offset and skips the PMIC write. Only an acknowledged write
updates the rate limiter and publishes the new epoch. Publication precedes saving the start. A deferred write
still retries that save. Only the first failed save and the first eight invalid epochs produce warnings.

The [host fixture](../../tests/drivers/rtc_rust.hpp) supplies simulated registers and time readings to the same
operations. [Rust units](src/tests.rs) retain individual epoch, voltage and offset conversions, and the
[restart workload](src/tests/firmware.rs) checks preservation across simulated boots. The original driver
remains available with `PECTIN_CPP_REFERENCE`. Firmware behavior and persistence still need Pi verification.
