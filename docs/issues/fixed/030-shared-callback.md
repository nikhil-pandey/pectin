# P030 · Shared Metal jobs used an incompatible callback signature

[Tracker](../README.md) / [Fixed](README.md) · Correctness · Native correction · Landed in `132c6aa`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Pending |

At `89854e2`, UBSan rejected the compositor call from the Metal renderer. The
registration cast a function accepting a surface pointer to one accepting `const void *`. Use a typed adapter
for both the plug-in and the shared-job test. Keep the public compositor signature and job ordering unchanged.
All 131 simulated jobs passed with native function-type and pointer-overflow checks enabled.

## Pending verification

Run shared Metal draws through the installed plug-in on the Pi. Check ordering and completion across both
renderers. The host comparison already covers the native function type.

## Code and checks

- [`device.m`](../../../graphics/metal/device.m)
- [`mfws.h`](../../../graphics/compositor/mfws.h)
- [`test_shared_jobs.c`](https://github.com/nikhil-pandey/pectin/blob/4f584496719239d68bc6c4fa3ec7067112b216d2/tests/graphics/test_shared_jobs.c)
