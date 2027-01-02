# Pectin HEVC provider

The ARM64 Metal plug-in links `//crates/hevc-videotoolbox` and
[`native/provider_spi.c`](native/provider_spi.c). The native constructor gives Rust the process name and
logger. Rust registers for dyld notifications outside WindowServer and supplies the eight VideoToolbox class
callbacks. The Intel Metal slice omits this provider. The [Cargo manifest](Cargo.toml) and
[Bazel target](BUILD.bazel) select the decoder and layout dependencies for ARM64 production only.
The engine workload uses both dependencies on ARM64 and Intel.

The provider lends its CoreMedia storage to the [engine](src/engine_ffi.rs). The engine holds the address
through the last nested emission and avoids borrowing the whole provider during reentry. It drops the queue
lock for frame delivery. Software sessions own independent references for the block and the completion
callback. A rejected decode can still complete inline, so the session mutex protects the choice between
callback release and draining the remaining references on close.

The [kernel client](src/kern_ffi.rs) owns its port. Its [session](src/engine_kernel.rs) closes before
unmapping the frame and bitstream buffers, including after a partial allocation. The job header and FIFO
remain adjacent in the same allocation for the variable-length IOKit submission.

## Host comparisons

Run `bazel test --config=ci //crates/hevc-videotoolbox:tests`. The `engine_test` target runs two direct Rust workloads.

- The [engine workload](src/engine/tests.rs) checks 165 emissions, 161 software submissions, eight simulated
  hardware jobs and 38,021 bytes of commands and inputs. It uses a [scripted device](src/engine/tests/iokit.rs)
  in place of the [native imports](src/platform.rs). It assembles the expected wire bytes from the standalone
  decoder, which still has a separate [decoder comparison](../../tests/hevc/decoder_parity.c).
- The [replay workload](src/ffi/tests.rs) covers 29,699 samples, snapshot retention, replacement at capacity,
  image release counts and the 48 MiB history limit.

The [session archive](src/sessions.rs) still serves the native kernel client, software decoder and SAND
comparisons. The [provider fixture](../../tests/hevc/provider_parity.c) checks the native constructor,
class records and callback layout using its own scripted engine. For upstream comparisons, see
`media/hevc/src/engine.c` and `media/hevc/src/kept.c` at `8b9bac3b`.

| Former location | Comparison-only code |
| --- | --- |
| `src/engine_client.rs` | [Copied engine.h callback table](src/comparison/client.rs) |
| `src/ffi.rs` | [Software sample ownership and snapshot adapters](src/comparison/kept.rs) |
| `src/kern_ffi.rs` | [Kernel client output slots](src/comparison/kernel.rs) |

These checks cover host behavior. Hardware submission, playback, callback timing and session teardown still
need final Pi verification.
