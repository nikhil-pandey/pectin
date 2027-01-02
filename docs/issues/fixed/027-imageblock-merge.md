# P027 · Moving an imageblock flush could invalidate live merge values

[Tracker](../README.md) / [Fixed](README.md) · Correctness · Native correction · Landed in `49cc9f8`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `1172e4d`, hoisting a flush out of a conditional inserted the mailbox
barrier ahead of live merge phis. An index used after the conditional passed Mesa validation and SSA
dominance checks before hoisting and failed validation immediately afterwards. Insert after the phis
so they keep their original predecessors. A second fixture with both values defined before the guard
lost its live phi entirely when the guard was removed. Preserve guards whose merge starts with a phi
and use the existing mailbox path for eligible flushes. Check that the merge survives independently
of comparing serialized output.

## How to verify

Exercise a live merge value with predecessors inside and outside the guard. Verify the merged value and
dominance after the pass, then compare serialized output for eligible flushes.

## Code and checks

- [`hoist.rs`](../../../crates/graphics-compiler/src/coarsen/hoist.rs)
- [`test_imageblock_hoist_nir.c`](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/graphics/test_imageblock_hoist_nir.c)
