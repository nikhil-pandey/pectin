# P125 · A Bluetooth command can wait past its deadline

[Tracker](../README.md) / [Open](README.md) · Bluetooth · Inherited · Seen at `5a88006`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

The [cold boot command loop](https://github.com/nikhil-pandey/pectin/blob/e055d43d2b646c06758216031cec670494fa7287/drivers/bluetooth/bluetooth_cyw43455.cpp) reads the clock twice.
The first reading controls the loop. The second computes the remaining time for the packet type byte.
If the deadline falls between those readings, unsigned subtraction can wrap. With no incoming data,
the poll can then wait for its full 500,000 µs cap. For example, with a deadline of 350,000 µs, the
loop accepts 349,999 µs and subtracts a second reading of 350,001 µs from 350,000 µs.

## Next check

Trace both readings and the first byte timeout with a delayed controller during cold startup. Check
normal command completion, the retry interval and the effect on firmware upload. Preserve the separate
timeouts for the event header and payload when evaluating a correction.

December 30, 2026 · Linux ARM64 · 26B131 target. Source inspection identified the unsigned arithmetic.
No live timeout or startup delay was measured.
