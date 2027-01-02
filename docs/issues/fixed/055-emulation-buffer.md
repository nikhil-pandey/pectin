# P055 · Unaligned emulation fixture overran its expected bytes

[Tracker](../README.md) / [Fixed](README.md) · Test · Upstream `03ea77b`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

On December 28, 2026, review of [check_form](https://github.com/nikhil-pandey/pectin/blob/6c7d26588ef18f67694303b5bfefc2f0f904dc55/tests/cpu/emulation.c) found that staging an eight-byte
operand at offset 31 wrote through byte 38 of a 32-byte array. The import reserves enough scratch space for
the widest operand. It preserves the 32 bytes copied to the test page, every comparison and the random sequence.
Run [the CPU suite](../../../tests/cpu/run.py) to exercise all 138 forms at 32 offsets in both implementations.
