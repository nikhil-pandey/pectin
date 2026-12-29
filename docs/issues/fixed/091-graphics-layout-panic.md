# P091 · Isolate shared graphics layout from the V3D panic handler

[Tracker](../README.md) / [Fixed](README.md) · Build · Seen during the port based on `d970067` · Fixed in `ed59744`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

An early [stencil pitch](../../rust-migration.md#metal-stencil-pitch) port made the hosted
[graphics compiler](../../../crates/graphics-compiler/Cargo.toml) depend on the entire V3D backend in
Cargo. Checking that compiler alone with `panic=abort` failed with Rust error `E0152`. Both `std` and
the [plug-in](../../../crates/graphics-v3d/src/lib.rs) supplied the `panic_impl` language item. The plug-in
needs its own abort handler to keep the hosted panic runtime out of the ARM64e slice. The draft Bazel
build already compiled the layout separately and did not expose this Cargo failure.

The [layout library](../../../crates/graphics-layout/src/lib.rs) contains only safe `no_std` arithmetic.
The compiler and V3D depend on it directly. The [Metal device target](../../../crates/graphics-metal/BUILD.bazel)
uses the same library. The compiler no longer imports V3D's native exports or its panic handler to compute
the pitch.

## Verification

On December 28, 2026, on Apple silicon running macOS 27.3 (26C62), the isolated compiler passed both checks.

```sh
cargo check --locked --offline --release -p pectin-graphics-compiler
RUSTFLAGS=-Cpanic=abort cargo check --locked --offline --release -p pectin-graphics-compiler
```

The combined release build with the compiler, V3D, Metal and GPU diagnostic also passed both panic
configurations. All 31 Bazel targets for the four graphics packages passed in the default, release
and native sanitizer profiles. Verifying stencil output on the Pi remains a separate graphics check.
