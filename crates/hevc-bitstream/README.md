# HEVC bitstream and pacing

This safe `no_std` library parses [parameter sets](src/params.rs) and [slices](src/slice.rs), maintains the
[decoded picture buffer](src/decoder.rs), emits [decoder commands](src/emit.rs) and implements
[temporal-layer pacing](src/pace.rs). The [VideoToolbox engine](../hevc-videotoolbox/src/engine.rs) links this
library directly. The optimized macOS provider keeps its abort strategy. The command and engine workloads
compile the same sources with the test harness's default unwind strategy.

The offline [CABAC generator](src/generate_contexts.rs) verifies the SHA-256 of the unmodified
[HM-16.22 header](../../ACKNOWLEDGMENTS.md#hevc) before asking Clang to expand its macros. It writes 154
initializers in BCM2712 context RAM order. Keep the [HM license](../../third_party/licenses/hm.txt) with the
[generated table](../../media/hevc/lib/cabac.h).

Run `python3 tools/hevc/contexts.py PATH/TO/ContextTables.h` from the repository root to print the header.
The [launcher](../../tools/hevc/contexts.py) builds `//crates/hevc-bitstream:generate-contexts` and sends
the source bytes on standard input. The generator runs separately from the runtime build.

Run `bazel test //crates/hevc-bitstream:tests //crates/hevc-layout:tests //crates/hevc-videotoolbox:tests`.
Repeat with `--config=release` and `--config=sanitize`. The [pacing workload](src/pace/tests.rs)
checks all state fields after each operation in the original playback sequences and 4,096 additional pictures.
It counts affordable layers directly from each measurement window. See `media/hevc/src/pace.c` at `8b9bac3b`
for the original implementation.

The [command workload](src/commands.rs) emits four pictures covering tiles, wavefront synchronization,
dependent slices, scaling data and partial blocks at both bit depths. It checks 60 register plans against
explicit writes and errors. Each FIFO prefix, unknown register and one-bit payload change has an independent
expected result. The aggregate checks retain the 35,059 acceptances and 13,619 rejections recorded for
`tests/hevc/commands_parity.c` at `3ed2fff8`.

The [decoder workload](src/decoder_test.rs) checks the original [synthetic headers](src/decoder_test/samples.rs)
against explicit picture and queue transitions, including all 55 truncated inputs, one-slot retries and both
overflow points. It checks the [expected command words](src/decoder_test/fifo.rs) after each operation.
The [decoder](src/types.rs) and [command records](../hevc-registers/src/abi.rs) retain their size, alignment
and offset checks. The [kernel service](../driver-hevc/native/service.hpp) checks the four records that still
cross the driver boundary. The former `hevcfe.h` status strings are captured in the Rust workload.

The [CABAC workload](src/contexts.rs) compares all 491,520 emitted bytes against an
[independent calculation](src/decoder_test/contexts.rs) using the [HM table](../../media/hevc/lib/cabac.h).
It covers all 1,536 combinations of slice type, initialization flag and signed quantization parameter.
On an Apple silicon Mac, `make test-hevc` also verifies the pinned command digest.
Playback, seek and teardown still need [reference board verification](../../docs/rust-retirement.md#hevc).

See `88080788` for the original `media/hevc/lib/{decoder,emit,params,slice}.c` and `internal.h`, the
`tests/hevc` decoder and context comparisons and the former `crates/hevc-decoder` archive.
