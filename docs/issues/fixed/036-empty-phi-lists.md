# P036 · Empty AIR phi lists caused null pointer arithmetic

[Tracker](../README.md) / [Fixed](README.md) · Memory · Native correction · Landed in `89854e2`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `2c3d612`, the shared-job test under UBSan stopped at each empty phi list in
`emit_cfg`. Mesa's iteration macro adds the byte count to the data pointer even when both are zero. Index
the existing elements by count so empty lists perform no pointer arithmetic. This also addresses the earlier
translation harness diagnostic. Nonempty lists retain their storage and traversal order.

## How to verify

Run the shared-job workload with native pointer-overflow checks enabled. Exercise blocks with empty and
nonempty lists and compare the ordering of stores for the nonempty case.

## Code and checks

- [`air2nir.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/compiler/air2nir.c)
- [`flow.rs`](../../../crates/graphics-air/src/air2nir/flow.rs)
- [`test_shared_jobs.c`](https://github.com/nikhil-pandey/pectin/blob/4f584496719239d68bc6c4fa3ec7067112b216d2/tests/graphics/test_shared_jobs.c)
