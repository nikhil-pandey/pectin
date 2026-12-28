# P052 · HEVC timestamp extremes still need a defined comparison

[Tracker](../README.md) / [Open](README.md) · Correctness · Inherited from C · Present at `9811a22`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Calculated | Host only |

At `9811a22`, `pace_seen` in `media/hevc/src/pace.c` compares timestamps using
`last + JUMP` and `last - JUMP`. These expressions can overflow signed 64-bit arithmetic near the endpoints.
The Rust port uses `abs_diff` to preserve the strict one-second threshold wherever the C comparison is defined.
The existing workload does not cover these extremes. No playback failure has been reproduced or native fix applied.

## Next check

Check timestamps near both signed limits with deltas just below, equal to and just above one second. Verify that
only the last delta resets pacing history. Use the documented threshold for cases where signed C arithmetic
overflows. Record the intended behavior before treating either implementation as the reference.

## Code and checks

- [`pace.c`](../../../media/hevc/src/pace.c)
- [`pace.rs`](../../../crates/hevc-decoder/src/pace.rs)
- [`pace_parity.c`](../../../tests/hevc/pace_parity.c)
