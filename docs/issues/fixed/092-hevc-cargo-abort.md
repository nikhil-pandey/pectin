# P092 · Keep each standalone HEVC archive’s panic handler

[Tracker](../README.md) / [Fixed](README.md) · Build · Seen at `cea881c` and `ed59744` · Fixed in `a7016c8`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

On December 28, 2026, a local Cargo build on Apple silicon running macOS 27.3 (26C62) forced
`panic=abort` across every library in the workspace. Rust reported that both `pectin-hevc-commands`
and `pectin-hevc-decoder` needed a `#[panic_handler]` function. This non-default invocation failed both
before and after the [graphics layout change](../fixed/091-graphics-layout-panic.md).

```sh
RUSTFLAGS=-Cpanic=abort cargo build --locked --offline --workspace --lib --release
```

The [VideoToolbox package](../../../crates/hevc-videotoolbox/Cargo.toml) enabled the `library` feature of
both [commands](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/hevc-commands/Cargo.toml) and [decoder](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/crates/hevc-decoder/Cargo.toml).
In this configuration the embedded [commands](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/hevc-commands/src/lib.rs) and
[decoder](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/crates/hevc-decoder/src/lib.rs) relied on [VideoToolbox](../../../crates/hevc-videotoolbox/src/lib.rs)
to supply the handler. Cargo also built both crates as standalone static libraries in the same workspace
invocation. Those archives then lacked their own handler.

At `ed59744` the usual workspace check and release library build passed. With the forced flag, excluding
only `pectin-hevc-videotoolbox` also passed. This comparison isolates the feature combination. The
[production Bazel build](../../../crates/hevc-videotoolbox/BUILD.bazel) selects separate Rust library
targets for the embedded code and gives the final archive its own panic handler. Its flags are unchanged.

## Correction

The [buffer layout](../../../crates/hevc-layout/src/lib.rs) and [bitstream implementation](../../../crates/hevc-bitstream/src/lib.rs)
now build as separate safe `no_std` libraries in Cargo and Bazel. Both native archives and the provider link
the code they need. No feature switches a standalone archive to an embedded build. The kernel keeps its own
trap, and the ARM64 provider uses the existing libSystem abort boundary.

## Verification

On December 29, 2026, ARM64 Azure Linux 3.0 reproduced both missing handlers. With `a7016c8`, both commands passed.

```sh
cargo build --locked --offline --workspace --lib --release
RUSTFLAGS=-Cpanic=abort cargo build --locked --offline --workspace --lib --release
```

Each build emitted the command, decoder and VideoToolbox archives with exactly one panic handler apiece.
The command archive exported three driver operations. The native decoder exposed ten decoder and three pacing
operations. The provider retained nine entry points and imported neither native comparison interface.

The ARM64 Apple cross-build with abort and link-time optimization produced no thread-local sections or
thread-local runtime imports in the provider. The freestanding ARM64 command archive contained one handler.
Linking just the three driver entry points discarded that handler and left no unresolved references.
All 28 HEVC checks passed in the default, release and native sanitizer profiles. The forced-abort CABAC
workload also matched the pinned digest. These are host checks. Playback and driver submission remain
part of the [final Pi verification](../../rust-retirement.md#hevc).
