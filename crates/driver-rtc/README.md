# DA9091 real-time clock

The [clock policy](src/clock.rs) and [mailbox protocol](src/mailbox.rs) serve the
[IORTC controller](src/controller.rs) from `drivers/rtc/rtc_bcm2712.cpp` at `d5565395`.
Each eight-word frame goes directly to the [shared VideoCore channel](../platform-mailbox-channel/README.md).
The [startup path](../../kernel/runtime/root_search.cpp) lends the permanent channel, optional charging
voltage and the target's IORTC method slots. An unready mailbox suppresses the register diagnostic.
After a failed exchange the logger sees any partial reply after the mailbox lock is released.

The [controller](src/controller.rs) uses the [shared class constructor](../kernel-iokit/src/service.rs).
It retains previous clocks across asynchronous termination. The [calendar](src/calendar.rs) keeps any
existing offset provider and takes over only when the PL031 monotonic clock is available. It preserves
the spelling of `kern.monotoniclock_offset_usecs` and its write permissions for the unprivileged `timed`
service. A microsecond reading also supplies an absolute timestamp when the requested size exceeds
eight bytes. The sysctl implementation handles short output buffers.

Each reading reports its raw seconds, whether the register was readable and whether its epoch is valid.
Only a readable sample updates the registry. Both a read failure and an invalid epoch return zero to IORTC.
The [battery report](src/battery.rs) supplies rounded voltages, presence and the startup message together.
Its bounded byte loop stays out of line because inlining the log prefix can call the freestanding `memcpy`,
which uses XNU’s reserved x18 register.

The IOKit lock protects the entire [calendar transaction](src/clock.rs), including the initial sample and
the DA9091 alarm register used to preserve the clock's start across boots. An existing alarm takes precedence.
After calendar registration, IORTC writes adjust the offset and sysctl writes convert it back to calendar time.
An unrepresentable conversion keeps the requested offset and skips the PMIC write. Only an acknowledged write
updates the rate limiter and publishes the new epoch. Publication precedes saving the start. A deferred write
still retries that save. Only the first failed save and the first eight invalid epochs produce warnings.

The [eight Rust tests](src/tests.rs) cover the DA9091 cases from `tests/drivers/rtc_host_test.cpp` at
`3ed2fff8`. The [firmware fixture](src/tests/firmware.rs) replays ten read replies and six write replies
through both the frame parser and the production sample and calendar operations. Its simulated registers
also check charging, write retries, rate limiting and preservation across restarts. The fixture supplies
frames at the RTC transport boundary. The [mailbox suite](../platform-mailbox/BUILD.bazel) exercises the
shared channel. Firmware behavior and persistence still need Pi verification.
