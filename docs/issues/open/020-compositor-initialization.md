# P020 · Compositor callers may observe setup before publication

[Tracker](../README.md) / [Open](README.md) · Concurrency · Inherited from C · Present at `203d427`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

At `203d427`, some callers read `g_inited` before acquiring
`g_lock` while setup writes it under that lock. The publication point remains native and unchanged. Check
whether the callers can actually overlap during startup before changing synchronization.

## Next check

Trace the first calls to setup, flush and scanout during concurrent WindowServer startup. Establish whether
an unlocked read can overlap publication. Require a consistent initialized state or document the ordering
that prevents overlap. [Atomic backend flags](../fixed/009-compositor-atomic-state.md) cover other state.

## Code and checks

- [`mfws.c`](../../../graphics/compositor/mfws.c)
- [`runtime.rs`](../../../crates/graphics-compositor/src/runtime.rs)
- [`runtime_parity.c`](../../../tests/graphics/runtime_parity.c)
