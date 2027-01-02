# P037 · Uninitialized loop history could hide a varying condition

[Tracker](../README.md) / [Fixed](README.md) · Correctness · Native correction · Landed in `2c3d612`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `6867c23`, MemorySanitizer reported a read of uninitialized stack storage in
`s32_uniform`. Branch traversal skips a slot before checking the condition for cycles. With a loop conditioned
on `threadID < 32`, placing that condition in the skipped slot changed the result from varying to uniform.
Zero-initialize the ancestor array in `s32_block_uniform` before traversal. The same reproducer reports a
varying condition and passes MemorySanitizer. Preserve the existing depth limit and branch traversal.

## How to verify

Check the divergent loop under MemorySanitizer against the corrected native reference. Compare the Rust
uniformity decision for the same branch and verify that a uniform control remains uniform.

## Code and checks

- [`flow.rs`](../../../crates/graphics-air/src/air2nir/flow.rs)
- [`flow_reference.inc`](https://github.com/nikhil-pandey/pectin/blob/2380d8a49de09b0d23792dacfe4c5f9d0801a72c/tests/graphics/reflect/flow_reference.inc)
- [`fixtures.c`](https://github.com/nikhil-pandey/pectin/blob/800585803f207126a06aea142f9aa0c46bccb38a/tests/graphics/reflect/fixtures.c)
