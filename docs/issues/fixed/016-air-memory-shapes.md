# P016 · AIR memory operations could exceed builder limits

[Tracker](../README.md) / [Fixed](README.md) · Memory · Native correction · Landed in `7fcae42`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `a309e3f`, a 17-lane OpenCL load overran the 16-element array under UBSan.
A 17-lane LLVM load and a 24-bit asynchronous copy triggered Mesa assertions on vector size and alignment.
An unsplit 64-bit secondary result stored to a private word shifted a 32-bit mask by 64. Reject these shapes
before invoking the builders. Preserve one-bit OpenCL loads for private and global pointers, and split ordinary
64-bit stores into word pairs as before. The corrected C translator matched all 12,116 original serialized
graphs and diagnostics in the Linux ARM64 memory comparison.

## How to verify

Check rejection of unsupported vector lengths and element widths under UBSan and debug Mesa. Compare legal
one-bit loads and split stores with the original shader output.

## Code and checks

- [`memory.rs`](../../../crates/graphics-air/src/air2nir/pointer/memory.rs)
- [`builtins.rs`](../../../crates/graphics-air/src/air2nir/pointer/builtins.rs)
- [`test_opencl.c`](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/graphics/test_opencl.c)
