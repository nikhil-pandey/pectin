# P092 · Forcing panic abort across the Cargo workspace leaves HEVC archives without handlers

[Tracker](../README.md) / [Open](README.md) · Build · Seen at `cea881c` and `ed59744`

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

The [VideoToolbox package](../../../crates/hevc-videotoolbox/Cargo.toml) enables the `library` feature of
both [commands](../../../crates/hevc-commands/Cargo.toml) and [decoder](../../../crates/hevc-decoder/Cargo.toml).
In this configuration the embedded [commands](../../../crates/hevc-commands/src/lib.rs) and
[decoder](../../../crates/hevc-decoder/src/lib.rs) rely on [VideoToolbox](../../../crates/hevc-videotoolbox/src/lib.rs)
to supply the handler. Cargo also builds both crates as standalone static libraries in the same workspace
invocation. Those archives then lack their own handler.

At `ed59744` the usual workspace check and release library build passed. With the forced flag, excluding
only `pectin-hevc-videotoolbox` also passed. This comparison isolates the feature combination. The
[production Bazel build](../../../crates/hevc-videotoolbox/BUILD.bazel) selects separate Rust library
targets for the embedded code and gives the final archive its own panic handler. Its flags are unchanged.

## Next check

When revisiting Cargo packaging, check the embedded libraries and standalone archives together with both
panic settings. Verify that each final archive has exactly one panic handler and that the ARM64e plug-in
remains free of hosted thread-local panic state.
