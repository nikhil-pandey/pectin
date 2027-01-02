# P029 · Pass completion could read a shared receipt without synchronization

[Tracker](../README.md) / [Fixed](README.md) · Concurrency · Native correction · Landed in `b34a30f`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

At `7c55f82`, two pass completion checks read the receipt before checking whether
the job was shared. The compositor can publish a shared receipt under its own lock while the compiler
holds the compiler lock. Check the shared flag first in both conditions so neither reads a concurrently
published value. The retirement path still loads the actual receipt with acquire ordering.

## Pending verification

Exercise concurrent compiler polling and compositor publication on the Pi. Confirm a shared pass never reads
the receipt during the early completion checks and retirement still observes the published value.

## Code and checks

- [`mfcs.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c)
- [`retirement.rs`](../../../crates/graphics-compiler/src/resources/retirement.rs)
- [`test_shared_jobs.c`](https://github.com/nikhil-pandey/pectin/blob/4f584496719239d68bc6c4fa3ec7067112b216d2/tests/graphics/test_shared_jobs.c)
