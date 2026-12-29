# HEVC bitstream and pacing

This safe `no_std` library parses [parameter sets](src/params.rs) and [slices](src/slice.rs), maintains the
[decoded picture buffer](src/decoder.rs), emits [decoder commands](src/emit.rs) and implements
[temporal-layer pacing](src/pace.rs). The [VideoToolbox engine](../hevc-videotoolbox/src/engine.rs) and the
[native comparison archive](../hevc-decoder/src/lib.rs) link this library directly. Each archive controls its
own panic handling.

Run `bazel test //crates/hevc-bitstream:tests //crates/hevc-decoder:tests`. The existing
[CABAC workload](../hevc-decoder/src/contexts.rs) uses the same Rust emitter and
[HM reference table](../../media/hevc/lib/cabac.h). The [comparison](../../tests/hevc/contexts_parity.sh)
checks all 1,536 slice type, initialization and signed quantization parameter combinations.
