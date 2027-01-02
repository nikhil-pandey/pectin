# BCM2712 power management

This crate supplies the [CPU governor](src/dvfs.rs), [PMIC telemetry](src/pmic.rs), [ACT LED](src/led.rs)
and [power button](src/button.rs). The [clock service](src/clocks.rs) and
[governor](src/clocks/governor.rs) replace the corresponding code in `platform/bcm2712/vc_mailbox.cpp`
at `be8add84`.

## Clock requests and thermal protection

The [firmware probe](../platform-mailbox/src/telemetry.rs) reads ARM and V3D ranges, temperatures and
the board revision. Each request has its own mailbox lock interval. Updating both targets and applying
their thermal limits then share one [clock transaction](../platform-mailbox-channel/src/channel.rs).
Every rate write keeps the firmware's turbo setting tied to the ARM request, as in Linux's
`clk-raspberrypi`. A turbo change can move V3D, so the governor checks that clock under a second
lock acquisition. It never writes CORE.

The watchdog thread starts before the AVS monitor is mapped. At `be8add84`, the worker slept for five
seconds before checking the mapping, with no synchronization against the boot thread installing it.
A delay does not exclude concurrent initialization. Rust publishes a successful map with a release store.
An earlier watchdog read sees the same unmapped state and requests the firmware temperature. Verify the
timing on the Pi, including the optional hardware watchdog's first five-second interval.

## CPU reporting

The [governor](src/dvfs.rs) builds the frequency table, bounds the boot settings, and selects the initial
level from the firmware reading. The boot switch takes precedence over an unusable clock range or tick rate.
An unavailable CPU count means one CPU. A zero rail sampling period keeps rail queries disabled.

The [clock reporter](src/cpu_report.rs) retains the original per-boot table even if a later governor
check reduces its operating range. It allocates the clock and IOService dispatch table together, using
the [generated slot count and two report indices](../../kernel/interfaces/build.py). Only the attached clock service
receives those methods. It publishes the reporter with release ordering after the legend and operating
points succeed. An unsuccessful registration restores the original methods before releasing the service.

After each ARM request, the governor counts failed acknowledgements separately from transitions. A nonzero
reply updates the level even when the rate was too high. A missing reply leaves the level unchanged.
The worker publishes the acknowledged rate with a release store. Under the mailbox lock it checks
V3D against the latest target and attempts restoration only after a successful read of a different rate.
The [governor cases](src/tests.rs) exercise startup, the load window and both clock replies. They
check two million seeded transitions against the stock 100 MHz frequency steps and simulate steady
workloads from 0 through 2600 MHz. The [output cases](src/dvfs_outputs.rs) check the operating points
copied to OSData, the little-endian bytes of the highest rate and the residency string at each
truncation boundary. Verify boot overrides, repeated clock failures and V3D restoration on the Pi.

The [governor thread](src/clocks/governor.rs) owns the [report schedule](src/dvfs/reporting.rs)
and uses the timestamp sampled immediately after waking for all deadlines. A rail sample requests publication
on the same wakeup. The thread samples the rails first, publishes to IORegistry next and logs the summary
last when all three are due. A disabled governor continues to wake every two seconds.

The [worker](src/clocks/governor.rs) lends a fixed residency buffer and the current load window
for one synchronous summary. Rust calls the same time-in-state formatter used for IORegistry. The native
logger borrows the text and readings until it returns. Only then does Rust clear the load totals and peak.
Firmware reads, sleep timing and the resulting reports still need verification on the Pi.

## Power rails

The [rail query](src/pmic.rs) sends `pmic_read_adc` through the [shared channel](../platform-mailbox-channel/)
and parses the reply directly. The governor supplies a 1,024-byte scratch buffer. The
[publisher](src/pmic_ffi.rs) times the first request before parsing, builds all 14 rail records from
one reply and publishes a new IORegistry dictionary. A failed command reports no rails even if an
older reply occupied the buffer. The [rail cases](src/tests.rs) check the parser and the published
reading fields with the same replies.

The [AppleSMC reader](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/crates/driver-sensors/src/smc_ffi.rs) checks the core rail validity flag with acquire
ordering before reading voltage and current separately. As in `vc_mailbox.cpp` at `8f17b8e2`, a new
sample can overlap those two relaxed loads. Verify whether readers can observe different sampling
intervals on the Pi before changing that synchronization contract.
The [simulated FIFO](../platform-mailbox-channel/src/channel/simulation.rs) sends 263-word frames
through the production channel and models a missing reply separately from an empty string.
Run the power suite with [run_cpu_dvfs_tests.sh](../../tests/drivers/run_cpu_dvfs_tests.sh).

## Power button

The Pi 5 firmware trees `bcm2712-rpi-5-b.dtb` and `bcm2712d0-rpi-5-b.dtb` describe the button as
`gpio-keys` on active-low GIO line 20 with a 50 ms debounce interval. The DA9091 PMIC reflects the
button level on that line and handles a long hold for hard power-off. The bootloader handles wake
from halt. The driver leaves the pin function and pull configuration intact.

The [HID service](src/button_service.rs) reads the boot mode before touching hardware.
It supplies the debounce and polling arguments together, then checks the sampled GPIO level and direction.
The [26B131 bindings](src/button_service/sys.rs) use the same checked method slots as the SMC service.
The driver selects the C0 or D0 pinctrl range before either register is read. It preserves all six firmware
queries made before pin selection. D0 maps 32 bytes and never reads the C0 pull register at offset 32.

The work loop lends the sample history and press counters exclusively for one [poll](src/button.rs).
Rust waits for the first stable release, timestamps an edge at its first stable sample, updates the counters and
returns the HID event, the arming transition and whether another sample is pending. Observe mode records edges
without dispatching an event. The timer continues when interrupts are unavailable. The service publishes
the reported state with a relaxed atomic store before updating the registry or calling IOKit. A concurrent
`copyEvent` passes an atomic snapshot with its query and never borrows the work-loop state.

The [12 button cases](src/button/tests.rs) exercise the production policy directly. They preserve the
original contact histories, polling phases and hold times around loginwindow’s 0.35 s and 1.5 s thresholds.
The Rust service checks the GPIO register layout and the 26B131 AppleVirtualPlatformButtons field IDs
at compile time. Run just the button cases with [run_pwrbtn_tests.sh](../../tests/drivers/run_pwrbtn_tests.sh).
Live interrupt and HID behavior still need verification on the Pi.

## Activity LED

The [ACT policy](src/led.rs) resolves the firmware GPIO, polarity, default state and trigger. For a valid
configuration the [startup adapter](src/led_ffi.rs) initializes the shared lock and computes the pages for
the 64-byte window. The [SDHCI adapter](../../drivers/storage/sdhci/sdhci_bcm2712.cpp) maps those pages and
provides separate windows for the two users of the bank. Rust reads the direction
register and leaves input pins untouched. For an output, Rust samples the data register, applies the
configured initial state and performs a separate write for the default-on trigger.

Startup publishes both physical levels before enabling SD activity. The [SD driver](../driver-sdhci/src/ffi/retry.rs)
reads the shared Rust activity record with acquire ordering and selects the level directly.
Each masked write takes the same [GPIO lock](../platform-bcm2712/src/aon.rs) as the card rails. The lock
is released before any sleep or load query.

A dedicated IOKit thread runs the fixed 500 ms on and off periods or a pair of 70 ms heartbeat pulses.
The heartbeat reads the one-minute load once per period. The Rust worker calls the XNU sysctl
and sleep interfaces. [Boot discovery](../driver-storage/src/startup/tree.rs) calls the LED policy directly.
SDHCI retains the [hardware activity record](native/led_policy.hpp).

The [header runner](../../tests/drivers/run_header_tests.sh) supplies each local BCM2712 firmware tree
and four modified copies to the [Rust workload](src/led/tests.rs). It checks pin 9 and SD activity by
default, heartbeat with the current level preserved, an active-high unknown trigger, a rejected controller
and an on state without a trigger. These inputs stay outside Bazel. Pin state, timing and simultaneous
SD traffic still need Pi verification.
