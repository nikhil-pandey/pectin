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
`drivers/sensors/smc_keys.hpp` at `d5f88acc`. The [Rust SMC interface](src/smc_requests.rs)
takes a locked fan snapshot for key lookup. A SoC temperature request takes a second snapshot, just as
the native implementation does. AppleSMC reads [published rail samples](../driver-power/src/pmic_ffi.rs)
directly from the power driver.

The [SMC service](src/smc_service.rs) and [thermal HID services](src/smc_service/thermal.rs) register
independently. The power driver supplies live SoC temperature. The NVMe controller supplies its online flag
and SMART temperature. Both reads start after the fan lock is released. An unavailable temperature yields
zero for AppleSMC and suppresses the HID event.

The [client](src/smc_service/client.rs) shares the checked [IOKit argument layout](../kernel-iokit/src/arguments.rs)
with GPIO. It snapshots the complete 80-byte selector 2 request before writing a reply, including for overlapping
buffers. Both transfers use byte accesses because the buffers may be unaligned and the freestanding bulk copy
can clobber XNU's reserved register x18. Closing or destroying a client releases its manual fan control.

The [Rust tests](src/fan/tests.rs) check the stock curve, PWM rounding, controller behavior and SMC directory
without firmware. The [local runner](../../tests/drivers/run_fan_tests.sh) also runs the controller checks on
each installed Pi 5 firmware tree. It modifies temporary copies to check alternate trips, missing tachometers,
invalid curves and routing. Only this runner supplies the private tree and case to the ignored firmware test.
