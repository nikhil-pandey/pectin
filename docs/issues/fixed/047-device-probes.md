# P047 · Concurrent device probes could select the wrong backend

[Tracker](../README.md) / [Fixed](README.md) · Concurrency · Rust port · Landed in `10a5fc7`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Pending |

At `42f1d27`, the compiler and compositor protect their own initialization with
different locks. Mesa calls back synchronously through one shared device pointer. Four concurrent probes in
`device_parity` reproduced a callback using another thread’s backend in the initial Rust translation. That
pointer could outlive the borrowed device. A dedicated mutex now covers only publication, probing and clearing
the pointer. The regression check exercises 1,024 probes and checks the backend on every query.

## Pending verification

Repeat simultaneous compiler and compositor startup on the Pi. Verify that every capability query reaches
the intended backend and neither caller observes a stale device.

## Code and checks

- [`device_ffi.rs`](../../../crates/graphics-v3d/src/device_ffi.rs)
- [`mfv3d_device_abi.c`](https://github.com/nikhil-pandey/pectin/blob/764e1c997472abf693404e168f17e7191d0c4ed4/crates/graphics-v3d/native/mfv3d_device_abi.c)
- [`device_parity.c`](https://github.com/nikhil-pandey/pectin/blob/8d8e538c2a1b663e9c849b82127b9189f8b888c3/tests/graphics/device_parity.c)
