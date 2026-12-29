# Metal compiler

The Rust compiler plans dispatches, prepares render passes and manages texture reuse. The native caller in
[`mfcs.c`](../../graphics/compiler/mfcs.c) owns the compiler lock, backend allocations, submissions and diagnostics.

[Shadow selection](src/shadow/cache.rs) identifies a reusable pinned texture or requests a new layout.
[Reservation](src/shadow.rs) applies eviction, wrapping, allocation, copy and pin rules while that lock stays held.
The caller records a miss before attempting a new allocation and counts a reused entry only after pinning succeeds.
Render passes can defer copies. Compute requests finish them before the texture is used.
The compiler and V3D use the same [Rust layout functions](../graphics-layout/src/image.rs) for blocks, stencil
storage, mip chains and tiled surfaces.

[Draw encoding](src/pass_ffi/draw.rs) reads the current variant after acquiring the compiler lock for each stencil
subdraw. Parameter blocks, [stage bindings](src/pass/bindings.rs) and vertex data share the same
[upload arena](src/resources.rs). Rust selects a mapped buffer from the pool only when the arena needs another one.
Native code allocates both UBO tables and attempts the parameter upload even if either allocation failed. It publishes
the parameter binding after packing, records the completed prefix of vertex attributes on failure and frees the tables
before unlocking. Client wrappers and GPU mappings stay with the pass.

[Draw state](src/pass_ffi/draw/state.rs) reads only the active fields of the locked subdraw. An empty scissor
publishes the viewport and ends encoding before depth, stencil, visibility and vertex setup. Visibility queries
and draws use the same [counter layout](src/pass.rs). Fixed-position bounds read the published UBO table and
vertex stride after encoding. Other read-only draws can record a partial scissor. The offline mip cache fixture
uses the comparison archive to supply that clip to its existing coverage cases.

[Pass completion](src/pass_ffi/finish.rs) runs final jobs, barriers and draw-triggered splits through the same
submission and shadow-copy code. A split preserves targets before mirror preparation and reloads the retained
colors only after the previous job has been destroyed. A final job checks visibility after successful submission
and publishes timing and cache updates only after readback. The native adapter retains the compiler lock,
command storage, GPU mappings, timestamp queries and backend calls throughout these operations.

[Pass dependencies](src/resources/retirement.rs) keep wrapper order, including duplicate handles. The recording
pass's wrappers stay immutable while the native caller waits on earlier passes. Each required storage wait precedes
the corresponding writer wait. A failed writer wait stops submission. Accepted asynchronous jobs publish writes
to the backend's existing writer table, skipping only proven shared reads.

Run `bazel test //crates/graphics-compiler:tests` for the host checks. The test-only `:comparison` archive exposes
individual decisions and synthetic geometry used by the existing C comparisons. The offline mip cache, depth
and stencil, and shared job fixtures use this archive to exercise copying, submission and splitting in isolation.
