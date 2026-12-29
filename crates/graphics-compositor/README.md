# Pectin compositor

The Metal build packs `//crates/graphics-compositor:graphics-compositor` and the native adapters in `libmfv3d.a`.
The compositor depends on [V3D](../graphics-v3d/src/compositor.rs) as a Rust library. Both use the same IOKit
writer tracker, performance counters and abort handler in each slice. The standalone GPU diagnostic links its
own hosted V3D backend.

The native adapter in [`mfws.c`](../../graphics/compositor/mfws.c) lends surface fields and opaque device resources
to Rust. Rust checks the dimensions and format before selecting a scanout pair or planning a clear. The adapter
reads the pair's layout only after validation. Hardware clear and draw callbacks retain their own lock scopes so
a failed hardware clear can follow the existing draw path.

Under the compositor lock, the queue checks each matching BO for CPU sync, waits for its sequence when required
and releases its borrow before invoking failure recovery. The slot keeps its storage until the GPU finishes and
any post-sync completes.

Run `bazel test --config=ci //crates/graphics-compositor:tests` for the Rust and native host checks. The
`testonly` target `//crates/graphics-compositor:comparison` enables the `comparison` feature for standalone C
workloads that inspect intermediate results. Compile those callers with `PECTIN_COMPOSITOR_COMPARISON` so the
operation tables include the scripted clocks, job capacity and allocator callbacks. Both variants check their
native and Rust layouts. The damage and end-to-end compositor workloads continue to link the production archive.

## Comparison sources

The Metal freshness check tracks every Rust file under `src/`. Adapters used only by the C comparisons moved
to [`comparison/`](comparison/mod.rs). In files shared with production, only the individual comparison entries
are feature gated.

| Former path | Current path |
| --- | --- |
| `src/batch_ffi.rs` | [`comparison/batch_ffi.rs`](comparison/batch_ffi.rs) |
| `src/picture_ffi.rs` | [`comparison/picture_ffi.rs`](comparison/picture_ffi.rs) |
| `src/rings_ffi.rs` | [`comparison/rings_ffi.rs`](comparison/rings_ffi.rs) |
| `src/schedule_ffi.rs` | [`comparison/schedule_ffi.rs`](comparison/schedule_ffi.rs) |
| `src/submission_ffi.rs` | [`comparison/submission_ffi.rs`](comparison/submission_ffi.rs) |

The original native implementations remain in place for upstream changes. Device waits, scanout and rendering
still need final Pi verification before hardware-dependent retirement.
