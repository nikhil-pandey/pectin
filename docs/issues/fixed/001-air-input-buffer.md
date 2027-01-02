# P001 · AIR translation leaked the main LLVM input buffer

[Tracker](../README.md) / [Fixed](README.md) · Memory · Rust port · Landed in `b6d78d2`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Measured | Pending |

Each translation copied its main bitcode input with `LLVMCreateMemoryBufferWithMemoryRangeCopy`. The C translator
at `735551f` released the module and context but left the copy allocated. The leak was already present at
`2aef36e`. Repeated shader compilation could accumulate a copy per translation.

The Rust translator parses through `Module::parse`. Its `Drop` implementation releases the module, buffer and
context in that order, including during a failed parse. The measurements below cover the successful workloads.

## Host comparison

On Linux ARM64, LeakSanitizer attributed the retained allocations to `mf_air_to_nir_linked` in the C translator.
Both runs used the same workloads, patched Mesa, LLVM 23.1 and host integration. The Rust results are from `815aa3d`.

| Workload | C allocations leaked | C bytes leaked | Rust leaks reported |
| --- | ---: | ---: | ---: |
| [OpenCL](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/graphics/test_opencl.c) | 2 | 4,906 | 0 |
| [Bit operations](https://github.com/nikhil-pandey/pectin/blob/b555f4872326705ee79564a9cc9418d7e51db4bb/tests/graphics/test_bits.c) | 14 | 124,838 | 0 |
| **Total** | **16** | **129,744** | **0** |

These are cumulative leaked bytes across the two workloads. Peak memory, bytes saved per frame and compilation
time were not measured.

## Pending verification

On the Pi, repeat the same cold shader compilation sequence with matched cache state and record retained memory
after each batch. Separate the effect of the shader cache from allocations that survive translation.

## Code and checks

- [`translate.rs`](../../../crates/graphics-air/src/llvm/translate.rs)
- [`llvm.rs`](../../../crates/graphics-air/src/llvm.rs)
