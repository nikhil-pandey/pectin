# Pi 5 fan and sensors

[Cooling discovery](src/cooling.rs) matches the firmware connector and thermal curve. A known connector with
an invalid curve still needs full cooling. [Startup](src/fan.rs) publishes the route, checks the requested mode
and plans the GPIO, RIO, pads, PWM and clock mappings with [the kernel page helper](../kernel-io-pages/src/lib.rs).
The [RP1 sequence](src/fan/rp1.rs) translates `drivers/sensors/fan_rp1.cpp` at `96b915a6`. It maps each range
in order and stops at the first failure. It sets full cooling before probing PWM1, checks the shared clock and
samples GPIO45 4,000 times. A failed probe or worker launch restores full cooling.
The [Rust driver](src/fan_driver.rs) owns all five mappings and uses the [IOKit register
accessors](../kernel-iokit/src/mmio.rs) and the ARM generic timer.

The worker samples the AVS monitor and uses the shared [VideoCore temperature
query](../platform-mailbox-channel/src/lib.rs) before taking the fan lock. The tachometer read, controller
update, PWM write and snapshot copy all use that lock. Registry publication follows unlock. The worker
updates V3D statistics on every second regular poll. The initial poll precedes thread creation.
Startup saves the active flag before handing off the controller. A failed launch permits exclusive access
for full cooling recovery. If the lock allocation fails, the startup snapshot remains immutable. A root
search without board discovery leaves the SMC service with zeroed fan readings.

The [key directory](src/smc.rs) preserves the 13 AppleSMC keys and their order from
`drivers/sensors/smc_keys.hpp` at `d5f88acc`. The [Rust SMC interface](src/smc_ffi.rs)
takes a locked fan snapshot for key lookup. A SoC temperature request takes a second snapshot, just as
the native implementation does. AppleSMC reads [published rail samples](../driver-power/src/pmic_ffi.rs)
directly from the power driver.

Live mailbox and NVMe reads enter their own Rust drivers. The [sensor interface](src/smc_ffi.rs) returns a
request before either read starts, then finishes the reply from its result. AppleSMC reports zero for an
unavailable temperature. HID suppresses the event. The [native service](../../drivers/sensors/smc_pi5.cpp) owns IOKit buffers and
client lifetime. The fan client identity is opaque to Rust. Closing or destroying a client releases its manual control.

The [Rust tests](src/fan/tests.rs) check the stock curve, PWM rounding, controller behavior and SMC directory
without firmware. The [local runner](../../tests/drivers/run_fan_tests.sh) also runs the controller checks on
each installed Pi 5 firmware tree. It modifies temporary copies to check alternate trips, missing tachometers,
invalid curves and routing. Only this runner supplies the private tree and case to the ignored firmware test.
