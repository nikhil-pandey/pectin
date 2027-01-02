# P024 · Concurrent flushes could refresh the same diagnostic cache

[Tracker](../README.md) / [Fixed](README.md) · Concurrency · Native correction · Landed in `efa8924`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `9ac1c03`, `mfws_flush_for` could refresh the shared switch buffer
and deadline outside the mutex used by the other readers. Concurrent refreshes would violate the Rust
adapter's exclusive borrow. Lock only the diagnostic lookup and unlock before calling `mfws_flush`.
With diagnostic file reads enabled, 24 callers resumed at the pause deadline under four environment
settings. Each run observed one refresh at that deadline. Normal builds skip the lookup and extra lock.

## How to verify

Enable diagnostic reads, release concurrent callers at the deadline and count refreshes. Confirm one refresh
per expiry and that the mutex is released before the actual flush.

## Code and checks

- [`mfws.c`](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/graphics/compositor/mfws.c)
- [`runtime.rs`](../../../crates/graphics-compositor/src/runtime.rs)
