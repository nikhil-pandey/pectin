# Pi 5 fan and sensors

[Cooling discovery](src/cooling.rs) matches the firmware connector and thermal curve. A known connector with
an invalid curve still needs full cooling. [Startup](src/fan.rs) publishes the route, checks the requested mode
and plans the GPIO, RIO, pads, PWM and clock mappings with [the kernel page helper](../kernel-io-pages/src/lib.rs).
The [RP1 sequence](src/fan/rp1.rs) translates `drivers/sensors/fan_rp1.cpp` at `96b915a6`. It maps each range
in order and stops at the first failure. It sets full cooling before probing PWM1, checks the shared clock and
samples GPIO45 4,000 times. A failed probe or worker launch restores full cooling. The
[native adapter](../../drivers/sensors/fan_rp1.cpp) owns the five mappings and supplies ordered 32-bit access
and microsecond delays.

The native worker reads the temperature before taking the fan lock. The tachometer read, controller update,
PWM write and snapshot copy all use that lock. The [registry publisher](src/ffi.rs) reads the copy after unlock,
then the worker updates V3D statistics on every second regular poll. The first poll precedes thread creation.
Startup saves the active flag before handing off the controller. Only a failed launch can change the program
or controller afterward without the lock.

The [key directory](src/smc.rs) preserves the 13 AppleSMC keys and their order from
`drivers/sensors/smc_keys.hpp` at `d5f88acc`. The [SMC service](../../drivers/sensors/smc_pi5.cpp)
supplies a locked fan snapshot for key lookup. A SoC temperature request takes a second snapshot, just as
the native implementation does. The PMIC callback only reads published rail samples.

Live mailbox and NVMe reads enter their own Rust drivers. The [sensor interface](src/smc_ffi.rs) returns a
request before either read starts, then finishes the reply from its result. AppleSMC reports zero for an
unavailable temperature. HID suppresses the event. Native code owns IOKit buffers, fan locking and client
lifetime. The fan client identity is opaque to Rust. Closing or destroying a client releases its manual control.

The [Rust tests](src/fan/tests.rs) check the stock curve, PWM rounding, controller behavior and SMC directory
without firmware. The [local runner](../../tests/drivers/run_fan_tests.sh) also runs the controller checks on
each installed Pi 5 firmware tree. It modifies temporary copies to check alternate trips, missing tachometers,
invalid curves and routing. Only this runner supplies the private tree and case to the ignored firmware test.
