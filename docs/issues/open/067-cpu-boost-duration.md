# P067 · CPU spends much of a light workload at the maximum clock

[Tracker](../README.md) / [Open](README.md) · Power · Predates the Rust port · Seen at `936d255`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | 4 GB observed, comparison pending |

The Pi 5 shares one ARM clock across four cores. A short burst on one core can raise the clock for all four
and delay the next decision by five seconds. The trigger for each observed boost and the effect on energy,
temperature and responsiveness remain unknown.

## Observation on December 27, 2026

On a 4 GB Pi 5 Model B Rev 1.0 running macOS 27.2.1 (26B131) from SD with external airflow, a signed-in
desktop averaged 8.5% CPU use across all cores over twelve five-second intervals after the startup hold.
The governor attributed 45.0 of 61.8 published seconds to 2,400 MHz. All 13 clock snapshots read about
1,500 MHz. Temperature ranged from 39.15 to 43.55°C.

The [governor thread](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) accounts elapsed time at the last clock
acknowledged by firmware before changing it, then periodically publishes the totals and a clock reading.
Publication boundaries can differ from the 59.96 seconds of wall time. The counters cannot establish actual
cycles executed or energy consumed. In another minute with only endpoint reads, the 2,400 MHz counter advanced
35.4 seconds. Background activity varied between runs. The earlier 83.15°C thermal event was on a different boot.

## What explains the delay

The [original governor](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/drivers/power/cpu_dvfs_governor.hpp) samples the busiest core every 100 ms.
Above 50% load, a boost from a lower level to the ceiling applies a multiplier of 50 to the next interval.
The [Rust port](../../../crates/driver-power/src/dvfs.rs) at `fd68bd3` retains the rule and
[defaults](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/crates/driver-power/native/dvfs_policy.hpp). The hardware recording predates that port.

These three parameters match the [Raspberry Pi OS Trixie configuration](https://github.com/RPi-Distro/raspberrypi-sys-mods/blob/pios/trixie/usr/lib/tmpfiles.d/raspberrypi-sys-mods-ondemand-governor.conf).
The [Linux ondemand governor](https://github.com/raspberrypi/linux/blob/rpi-6.12.y/drivers/cpufreq/cpufreq_ondemand.c#L104-L163)
uses the same delay mechanism. Pectin uses a different proportional rule below the threshold. Matching the
parameters does not establish equivalent behavior under XNU.

## Next check

1. After the 60-second boot hold, record the reason for each upward transition, elapsed time, per-core idle
   tick deltas, failed counter reads, temperature and requested, acknowledged and measured clock rates.
   A failed idle-counter read counts as full load. Check for it separately from real bursts.
2. Repeat settled desktop idle, brief interactive work and sustained CPU work on the same build with the
   default factor of 50 and `pi5_dvfs_down=5` (500 ms). Keep airflow, displays and background activity matched.
   Use one monitoring session and compare with an endpoint-only run. Repeat on the 8 GB reference board.
3. Compare time at each frequency, input latency, completion time, clock changes, temperature and board input
   energy for the same work. [VDD_CORE](../../cooling.md#power-readings) alone cannot measure total board energy.
   If shorter holds reduce time at 2,400 MHz without saving energy, investigate idle states and wakeups before
   changing the default. Keep the [existing policy checks](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tests/drivers/cpu_dvfs_host_test.cpp) separate
   from the hardware comparison.
