# P017 · OpenCL shuffle accepted mismatched element widths

[Tracker](../README.md) / [Fixed](README.md) · Correctness · Native correction · Landed in `9e94fe7`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `83d4b60`, a two-input shuffle with 8-bit and 16-bit elements emitted
two `bcsel` operations with inconsistent source widths. Mesa requires the selected values to have equal
widths. The Rust builder rejects mismatched inputs after operand lookup and before emitting any instructions.
The corrected C translator reported the mismatch and matched the original output on 120 valid shuffles.

## How to verify

Run the mixed-width shuffle and a matching-width control. Require the diagnostic before instruction emission
for the mixed pair and matching shader output for the control.

## Code and checks

- [`opencl.rs`](../../../crates/graphics-air/src/air2nir/opencl.rs)
- [`opencl.rs`](../../../crates/graphics-air/src/nir/opencl.rs)
- [`test_opencl.c`](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/graphics/test_opencl.c)
