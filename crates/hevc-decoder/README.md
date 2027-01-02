# Pectin HEVC decoder

The [VideoToolbox engine](../hevc-videotoolbox/src/engine.rs) links the [bitstream and pacing library](../hevc-bitstream/)
and [buffer layout library](../hevc-layout/) directly. The [kernel service](../../drivers/video/hevc_service.cpp) uses
the [Rust driver](../driver-hevc/) for sizing, register writes and FIFO validation. Only the native comparisons
link the `//crates/hevc-commands` archive. The command, decoder and provider archives
can each choose their own [panic handling](../../docs/issues/fixed/092-hevc-cargo-abort.md).

## Host checks

Run the three suites from the repository root. Repeat with `--config=release` and `--config=sanitize`.
The sanitizer profile instruments native callers and references.

```sh
bazelisk test //crates/hevc-commands:tests //crates/hevc-decoder:tests //crates/hevc-videotoolbox:tests
```

The standalone `//crates/hevc-decoder` archive supplies the native decoder comparison. The
[direct pacing workload](../hevc-bitstream/src/pace/tests.rs) checks state after every operation.
The [CABAC workload](src/contexts.rs) calls the Rust writer directly. [Parity](../../tests/hevc/contexts_parity.sh)
compares its output with the original [C writer workload](../../tests/hevc/contexts.c) for all 1,536 combinations
of slice type, initialization flag and signed quantization parameter. Both writers use [the HM context table](../../media/hevc/lib/cabac.h).

On an Apple silicon Mac, run `make test-hevc` to check the Rust command stream against the pinned digest,
compare both public headers and exercise real CoreVideo surfaces. Playback, seek and teardown still need
[reference board verification](../../docs/rust-retirement.md#hevc).
