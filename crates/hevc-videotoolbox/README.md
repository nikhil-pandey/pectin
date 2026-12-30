# Pectin HEVC provider

The ARM64 Metal plug-in links `//crates/hevc-videotoolbox` and
[`native/provider_spi.c`](native/provider_spi.c). The native constructor gives Rust the process name and
logger. Rust registers for dyld notifications outside WindowServer and supplies the eight VideoToolbox class
callbacks. The Intel Metal slice omits this provider. The [Cargo manifest](Cargo.toml) and
[Bazel target](BUILD.bazel) select the decoder and layout dependencies for ARM64 production only.
The session comparisons keep both dependencies on either architecture.

The provider lends its CoreMedia storage to the [engine](src/engine_ffi.rs). The engine holds the address
through the last nested emission and avoids borrowing the whole provider during reentry. It drops the queue
lock for frame delivery. Software sessions own independent references for the block and the completion
callback. A rejected decode can still complete inline, so the session mutex protects the choice between
callback release and draining the remaining references on close.

The [kernel client](src/kern_ffi.rs) owns its port. Its [session](src/engine_kernel.rs) closes before
unmapping the frame and bitstream buffers, including after a partial allocation. The job header and FIFO
remain adjacent in the same allocation for the variable-length IOKit submission.

## Host comparisons

Run `bazel test --config=ci //crates/hevc-videotoolbox:tests`. The session target uses a scripted native client
on ARM64 and Intel. The provider target runs the native constructor and class records against a scripted engine.
The [C implementations](../../media/hevc/src/) remain available for comparison and upstream changes.

| Former location | Comparison-only code |
| --- | --- |
| `src/engine_client.rs` | [Copied engine.h callback table](src/comparison/client.rs) |
| `src/ffi.rs` | [Sample, list and snapshot adapters](src/comparison/kept.rs) |
| `src/kern_ffi.rs` | [Kernel client output slots](src/comparison/kernel.rs) |

These checks cover host behavior. Hardware submission, playback, callback timing and session teardown still
need final Pi verification.
