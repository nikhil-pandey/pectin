# Pi 5 fan and sensors

[Cooling discovery](src/cooling.rs) matches the firmware connector and thermal curve. A known connector with
an invalid curve still needs full cooling. [Startup](src/fan.rs) publishes the route, checks the requested mode
and plans the GPIO, RIO, pads, PWM and clock mappings with [the kernel page helper](../kernel-io-pages/src/lib.rs).
The [RP1 adapter](../../drivers/sensors/fan_rp1.cpp) maps each range in order and stops at the first failure.
It keeps the clock interlock, register barriers, delays and electrical sampling together. Rust requests full
cooling before the PWM probe and restores it if the probe fails.

The native worker reads the temperature before taking the fan lock. The tachometer read, controller update,
PWM write and snapshot copy all use that lock. The [registry publisher](src/ffi.rs) reads the copy after unlock,
then the worker updates V3D statistics on every second regular poll. The first poll precedes thread creation.
Startup saves the active flag before handing off the controller. Only a failed launch can change the program
or controller afterward without the lock.

The [SMC service](../../drivers/sensors/smc_pi5.cpp) supplies the key catalogue and a fan snapshot to the
[key directory](src/smc.rs). The native service owns the IOKit buffers, telemetry reads and client lifetime.
The fan client identity is opaque to Rust. Closing or destroying a client releases its manual control.

The [native fixture](../../tests/drivers/fan_test.cpp) compares the original C++ controller with the Rust driver.
The [Rust unit](src/fan/tests.rs) also checks the four PWM rounding cases directly.
