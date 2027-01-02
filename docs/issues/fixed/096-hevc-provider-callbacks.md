# P096 · Match the HEVC provider’s scripted software callbacks to the engine table

[Tracker](../README.md) / [Fixed](README.md) · HEVC · Host fixture · Seen at `6ad324f`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

The [provider comparison](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/tests/hevc/provider_parity.c) invokes the worker callbacks published by
the C and Rust providers. The [engine table](https://github.com/nikhil-pandey/pectin/blob/8d8e538c2a1b663e9c849b82127b9189f8b888c3/media/hevc/src/engine.h) takes a `void *` software
session. The [software decoder](https://github.com/nikhil-pandey/pectin/blob/8d8e538c2a1b663e9c849b82127b9189f8b888c3/media/hevc/src/software.h) takes a `struct mhs *`. The Rust fixture
placed the decoder functions directly in the table. Calling them through a different function type is
undefined even when both pointer representations match.

The [scripted provider](../../../crates/hevc-videotoolbox/src/provider_test.rs) now supplies callbacks
with the engine signatures. They recover the opaque session pointer before calling the decoder.
The [comparison table](https://github.com/nikhil-pandey/pectin/blob/8d8e538c2a1b663e9c849b82127b9189f8b888c3/crates/hevc-videotoolbox/src/comparison/client.rs) preserves the
`struct kept *` parameter types throughout. The [production engine](../../../crates/hevc-videotoolbox/src/engine_ffi.rs)
calls the Rust software session directly. The [C reference](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/media/hevc/src/provider.c) already
uses matching adapters.

## Verification

On December 29, 2026, Clang 18.1.8 with UBSan on ARM64 Azure Linux 3.0.20261207 rejected the indirect call
to `mhs_close` at line 345. Correcting only that callback exposed the same failure for `mhs_give` at line 348.
With both adapters, all nine VideoToolbox checks passed with Clang ASan and UBSan in default and release
configurations. The unchanged workload matched five registrations, three engines, two submissions,
eleven emissions and the cropped image planes. The production archive retained its nine provider entry points
and imported no scripted engine or software decoder functions.

```sh
bazelisk test --config=ci --config=release --config=sanitize --nocache_test_results \
    --repo_env=CC="$(command -v clang)" --repo_env=CXX="$(command -v clang++)" --repo_env=BAZEL_COMPILER=clang \
    //crates/hevc-videotoolbox:tests
```

The fixture simulates VideoToolbox. Live playback remains part of the [final Pi checks](../../rust-retirement.md#hevc).
