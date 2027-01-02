# P020 · Compositor callers may observe setup before publication

[Tracker](../README.md) / [Open](README.md) · Concurrency · Inherited from C · Present at `203d427`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

At `203d427`, some callers read `g_inited` before acquiring `g_lock` while setup wrote the byte under that lock.
The production Rust port uses a shared `AtomicBool` for the same byte. Relaxed loads and stores make each access
atomic while preserving the existing early return checks. The mutex still protects the device. Setup publishes
the attempt before opening the log, even if device setup subsequently fails. The comparison fixture retains
its plain boolean.

Host inspection of the native and Rust LLVM output confirmed atomic byte accesses, including the replacement
backend path. The offline failure and cold and warm cache runs passed. These checks leave the ordering of real
WindowServer callers unverified.

## Next check

Trace the first calls to setup, flush and scanout during concurrent WindowServer startup. Establish whether
an unlocked read can overlap publication and whether any early return drops required work. Confirm that callers
using the device wait for setup to release the mutex and handle failure correctly.
[Atomic backend flags](../fixed/009-compositor-atomic-state.md) cover other state.

## Code and checks

- [`mfws.c`](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/graphics/compositor/mfws.c)
- [`runtime_ffi.rs`](../../../crates/graphics-compositor/src/runtime_ffi.rs)
- [`runtime.rs`](../../../crates/graphics-compositor/src/runtime.rs)
- [`runtime_parity.c`](https://github.com/nikhil-pandey/pectin/blob/6c7d26588ef18f67694303b5bfefc2f0f904dc55/tests/graphics/runtime_parity.c)
