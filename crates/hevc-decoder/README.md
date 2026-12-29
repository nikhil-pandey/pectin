# Pectin HEVC decoder

The [VideoToolbox engine](../hevc-videotoolbox/src/engine.rs) uses `//crates/hevc-decoder:decoder` for
bitstream parsing, picture management, command generation and pacing. Its [session](../hevc-videotoolbox/src/engine_kernel.rs)
calls `//crates/hevc-commands:layout` directly for buffer sizes. Both Rust libraries ship inside the
[ARM Metal provider](../../graphics/metal/build.py). The [kernel service](../../drivers/video/hevc_service.cpp)
uses the separate `//crates/hevc-commands` archive for sizes, register writes and FIFO validation.

## Host checks

Run the three suites from the repository root. Repeat with `--config=release` and `--config=sanitize`.
The sanitizer profile instruments native callers and references.

```sh
bazelisk test //crates/hevc-commands:tests //crates/hevc-decoder:tests //crates/hevc-videotoolbox:tests
```

The standalone `//crates/hevc-decoder` archive supplies the native decoder and pacing comparisons only.
The [CABAC workload](src/contexts.rs) calls the Rust writer directly. [Parity](../../tests/hevc/contexts_parity.sh)
compares its output with the original [C writer workload](../../tests/hevc/contexts.c) for all 1,536 combinations
of slice type, initialization flag and signed quantization parameter. Both writers use [the HM context table](../../media/hevc/lib/cabac.h).

On an Apple silicon Mac, run `make test-hevc` to check the Rust command stream against the pinned digest,
compare both public headers and exercise real CoreVideo surfaces. Playback, seek and teardown still need
[reference board verification](../../docs/rust-retirement.md#hevc).
