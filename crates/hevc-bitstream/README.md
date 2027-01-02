# HEVC bitstream and pacing

This safe `no_std` library parses [parameter sets](src/params.rs) and [slices](src/slice.rs), maintains the
[decoded picture buffer](src/decoder.rs), emits [decoder commands](src/emit.rs) and implements
[temporal-layer pacing](src/pace.rs). The [VideoToolbox engine](../hevc-videotoolbox/src/engine.rs) and the
[native comparison archive](../hevc-decoder/src/lib.rs) link this library directly. Each archive controls its
own panic handling.

The offline [CABAC generator](src/generate_contexts.rs) verifies the SHA-256 of the unmodified
[HM-16.22 header](../../ACKNOWLEDGMENTS.md#hevc) before asking Clang to expand its macros. It writes 154
initializers in BCM2712 context RAM order. Keep the [HM license](../../third_party/licenses/hm.txt) with the
[generated table](../../media/hevc/lib/cabac.h).

Run `python3 tools/hevc/contexts.py PATH/TO/ContextTables.h` from the repository root to print the header.
The [launcher](../../tools/hevc/contexts.py) builds `//crates/hevc-bitstream:generate-contexts` and sends
the source bytes on standard input. The generator runs separately from the runtime build.

Run `bazel test //crates/hevc-bitstream:tests //crates/hevc-decoder:tests`. The [pacing workload](src/pace/tests.rs)
checks all state fields after each operation in the original playback sequences and 4,096 additional pictures.
It counts affordable layers directly from each measurement window. See `media/hevc/src/pace.c` at `8b9bac3b`
for the original implementation.

The [command workload](src/commands.rs) emits four pictures covering tiles, wavefront synchronization,
dependent slices, scaling data and partial blocks at both bit depths. It checks 60 register plans against
explicit writes and errors. Each FIFO prefix, unknown register and one-bit payload change has an independent
expected result. The aggregate checks retain the 35,059 acceptances and 13,619 rejections recorded for
`tests/hevc/commands_parity.c` at `3ed2fff8`. The Rust test harness requires unwinding, so the command and
engine workloads build the same sources with the default test panic strategy. The optimized macOS provider
and native decoder archive keep their abort strategy.

The [CABAC workload](../hevc-decoder/src/contexts.rs) uses the same Rust emitter and
[HM reference table](../../media/hevc/lib/cabac.h). The [comparison](../../tests/hevc/contexts_parity.sh)
checks all 1,536 slice type, initialization and signed quantization parameter combinations.
