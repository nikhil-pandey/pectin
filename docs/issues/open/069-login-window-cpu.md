# P069 · Login window keeps two services busy

[Tracker](../README.md) / [Open](README.md) · Performance · Upstream report · Seen at `936d255`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Partial | 4 GB observed, sustained check pending |

Before a user signs in, `audiomxd` and `configd` can keep more than one CPU core busy.
[Upstream issue 21](https://github.com/Cosmo/pectin/issues/21) includes an 8 GB Pi 5 trace pointing to
repeated audio routing connection attempts and console-user lookups. The [Pi 500+ report](../../status.md#high-cpu-usage-at-the-login-window)
also distinguishes a signed-out machine from a locked session.

## Observation on December 27, 2026

On a 4 GB Pi 5 running macOS 27.2.1 (26B131) from SD, four samples two seconds apart ended about
15 seconds before the login event. The process readings were 76.6–77.4% of one core for `audiomxd`
and 27.0–38.9% for `configd`. All four measured clocks were near 2,400 MHz. A later 94-second signed-in
interval showed no increase in cumulative CPU time for either PID at 0.01-second resolution.

This establishes a local pre-login burst. Startup work could contribute. The short recording cannot
establish its duration or confirm the same call stacks as the upstream report.

## Next check

On the next unattended boot, allow startup to settle and collect several minutes of process CPU time,
clock residency and service activity before login. Repeat on the desktop and after locking the same session.
If sustained, sample both busy threads and identify the connection that fails before changing audio or
Bluetooth behavior. Compare with a Mac on the same OS build. A fix should let the signed-out system idle
while preserving login, HDMI audio and Bluetooth routing. Use the [Pi hardware checklist](../../../tests/pi/README.md).
