# P004 · HEVC format probing requests 65,664 extra bytes

[Tracker](../README.md) / [Open](README.md) · Memory · Regression · Changed in `42f1d27`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Measured | Pending |

The C `mhe_probe` allocates a decoder. Rust uses `Storage::new` to allocate a parser that also contains an unused
command header and an 8,192-entry FIFO. The buffer is freed when probing finishes. This is a temporary allocation
per format probe. It does not accumulate per frame.

The Linux ARM64 release [engine comparison](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/hevc/engine_parity.c) at `815aa3d` contains both
implementations. The allocation arguments in the compiled functions establish the difference.

| Function | Allocation | Bytes requested |
| --- | --- | ---: |
| `native_mhe_probe` | `malloc(0x2a740)` | 173,888 |
| `mhe_probe` | `calloc(1, 0x3a7c0)` | 239,552 |
| **Increase** | **8,192 × 8 + 128** | **65,664** |

This measures the requested allocation size. Allocator behavior and page use determine the actual memory cost.

## Next check

Compare repeated probes on the Pi using the same headers, allocator and build settings. Measure resident memory
and probe time. If a decoder-only allocation is used, check the compiled size and rerun valid and truncated header
cases to preserve probe results.

## Code and checks

- [`engine.c`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/media/hevc/src/engine.c)
- [`engine_ffi.rs`](../../../crates/hevc-videotoolbox/src/engine_ffi.rs)
- [`engine.rs`](../../../crates/hevc-videotoolbox/src/engine.rs)
- [`engine_kernel.rs`](../../../crates/hevc-videotoolbox/src/engine_kernel.rs)
