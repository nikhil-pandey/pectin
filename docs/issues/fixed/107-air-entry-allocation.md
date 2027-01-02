# P107 · Check AIR arena storage before borrowing it

[Tracker](../README.md) / [Fixed](README.md) · Compiler · Introduced in `99eef0a` · Fixed in `90ad1bd`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Host only |

The [entry adapter](../../../crates/graphics-air/native/air_entry_abi.c) used a nullable arena allocation
for the value cache. The [Rust handle](../../../crates/graphics-air/src/nir/values.rs) represents a
non-null record. Passing a null value across that boundary would violate the Rust representation even
before dereferencing the handle. The original [C translator](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/compiler/air2nir.c)
already required allocation to succeed.

The adapter now terminates on allocation failure before publishing a cache entry or copying nonempty
phi lists and aggregate members. Empty aggregates need no allocation. No fallback shader is produced.
The optimized host object retained the failure branches and the same exported names. Both production
and comparison archives linked with the LLVM 23.1.7 cleanup pass. No allocation failure was injected.
