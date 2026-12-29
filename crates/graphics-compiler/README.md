# Metal compiler

The Rust compiler plans dispatches, prepares render passes and manages texture reuse. The native caller in
[`mfcs.c`](../../graphics/compiler/mfcs.c) owns the compiler lock, backend allocations, submissions and diagnostics.

[Shadow selection](src/shadow/cache.rs) identifies a reusable pinned texture or requests a new layout.
[Reservation](src/shadow.rs) applies eviction, wrapping, allocation, copy and pin rules while that lock stays held.
The caller records a miss before attempting a new allocation and counts a reused entry only after pinning succeeds.
Render passes can defer copies. Compute requests finish them before the texture is used.
The compiler and V3D use the same [Rust layout functions](../graphics-layout/src/image.rs) for blocks, stencil
storage, mip chains and tiled surfaces.

[Pass dependencies](src/resources/retirement.rs) keep wrapper order, including duplicate handles. The recording
pass's wrappers stay immutable while the native caller waits on earlier passes. Each required storage wait precedes
the corresponding writer wait. A failed writer wait stops submission. Accepted asynchronous jobs publish writes
to the backend's existing writer table, skipping only proven shared reads.

Run `bazel test //crates/graphics-compiler:tests` for the host checks. The test-only `:comparison` archive exposes
individual decisions and synthetic geometry used by the existing C comparisons. Production bindings call the Rust
implementations directly.
