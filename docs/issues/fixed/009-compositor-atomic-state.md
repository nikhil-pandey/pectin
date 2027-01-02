# P009 · Compositor probes and statistics used unsynchronized reads

[Tracker](../README.md) / [Fixed](README.md) · Concurrency · Rust port · Landed in `92bde56`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

At `2aef36e`, compositor probes read the environment and backend availability while other callers could update
them. Statistics also read counters without holding their writers’ mutex. The Rust runtime uses atomic values for
these individual accesses. A collection of counters can still describe different instants.

Offline failure recovery and cold and warm cache runs passed. These do not reproduce the original concurrent reads.
The native [initialization flag](../open/020-compositor-initialization.md) remains a separate issue.

## Pending verification

Overlap WindowServer startup, availability probes, failure recovery and statistics reads on the Pi. Check that
recovery remains observable and individual counters survive concurrent updates.

## Code and checks

- [`mfws.c`](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/graphics/compositor/mfws.c)
- [`runtime.rs`](../../../crates/graphics-compositor/src/runtime.rs)
- [`runtime_parity.c`](https://github.com/nikhil-pandey/pectin/blob/6c7d26588ef18f67694303b5bfefc2f0f904dc55/tests/graphics/runtime_parity.c)
