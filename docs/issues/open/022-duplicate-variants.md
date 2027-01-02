# P022 · Concurrent draw polls may queue the same shader twice

[Tracker](../README.md) / [Open](README.md) · Concurrency · Inherited from C · Present at `1ff2872`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

At `1ff2872`, a draw poll releases the pipeline lock between
its final variant lookup and insertion in `rp_queue_compile`. Two concurrent pollers could enqueue the
same key. Static review found the same ordering in the port. Reproduce with concurrent callers before
changing queue behavior. The single-poller tests do not establish whether this occurs in practice.

## Next check

Place two callers at the final lookup for one uncached variant. Count enqueue operations and compilations
and verify both callers receive the result. Repeat under concurrent cold pipeline creation on the Pi.

## Code and checks

- [`mfcs.c`](../../../graphics/compiler/mfcs.c)
- [`compile.rs`](../../../crates/graphics-compiler/src/schedule/compile.rs)
- [Scheduling workload](../../../crates/graphics-compositor/src/schedule/tests.rs)
