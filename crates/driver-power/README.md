# BCM2712 power management

This crate supplies the [CPU governor](src/dvfs.rs), [PMIC telemetry](src/pmic.rs), [ACT LED](src/led.rs)
and [power button](src/button.rs) policies. Native drivers own the hardware registers, locks and IOKit services.

## Power button

The [HID service](../../drivers/power/pwrbtn_bcm2712.cpp) reads the boot mode before touching hardware.
It supplies the debounce and polling arguments together, then checks the sampled GPIO level and direction.
The [native interface](native/button_policy.hpp) verifies bank zero and pin 20 at compile time. This permits
direct register offsets even in the interrupt handler. Native diagnostics select the C0 or D0 pinctrl range
before either register is read.

The work loop lends the sample history and press counters exclusively for one [poll](src/button_ffi.rs).
Rust waits for the first stable release, timestamps an edge at its first stable sample, updates the counters and
returns the HID event, the arming transition and whether another sample is pending. Observe mode records edges
without dispatching an event. The native timer continues when interrupts are unavailable. Native code publishes
the reported state with a relaxed atomic store before updating the registry or calling IOKit. A concurrent
`copyEvent` passes an atomic snapshot with its query and never borrows the work-loop state.

The [existing contact histories](../../tests/drivers/pwrbtn_host_test.cpp) use the production poll operation.
`PECTIN_CPP_REFERENCE` retains the original C++ driver for comparison. Live interrupt and HID behavior still
need verification on the Pi.
