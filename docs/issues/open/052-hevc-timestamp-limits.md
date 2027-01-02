# P052 · The C HEVC pacing comparison overflows at timestamp limits

[Tracker](../README.md) / [Open](README.md) · Correctness · Inherited from C · Present at `9811a22`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `9811a22`, `pace_seen` in `media/hevc/src/pace.c` compares timestamps using
`last + JUMP` and `last - JUMP`. These expressions can overflow signed 64-bit arithmetic near the endpoints.
The Rust port uses `abs_diff` to preserve the strict one-second threshold wherever the C comparison is defined.
The existing parity workload does not cover these extremes.

## Mac verification

On December 27, 2026, at `67db4c3` on Apple silicon running macOS 27.3 (26C62), a focused probe started
at `INT64_MAX` and stepped backward, then started at `INT64_MIN` and stepped forward. UBSan reported signed
overflow in both C expressions. The table shows the number of pictures retained after the second timestamp.
Both directions gave the same counts.

| Absolute difference (µs) | Expected | C in this run | Rust |
| ---: | ---: | ---: | ---: |
| 999,999 | 2 | 1 | 2 |
| 1,000,000 | 2 | 1 | 2 |
| 1,000,001 | 1 | 1 | 1 |

Rust reset history only for a gap greater than one second. Since the C arithmetic is undefined at these
limits, its observed counts cannot establish the expected result. No playback failure was demonstrated.

## Next check

When correcting the C reference, repeat both directions under UBSan and require the expected counts without
overflow. Recheck the existing parity workload over the range where the original comparison is defined.

## Code and checks

- [`pace.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/media/hevc/src/pace.c)
- [`pace.rs`](../../../crates/hevc-bitstream/src/pace.rs)
- [`pace_parity.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/hevc/pace_parity.c)
