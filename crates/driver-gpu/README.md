# Pectin V3D driver

The [hardware driver](../../drivers/gpu/v3d71_hw.cpp) holds the buffer lock while Rust
[resolves addresses](src/memory.rs) and [checks job endpoints](src/submission.rs). Native code authorizes each
buffer and pins it until retirement. The [queue](src/queue.rs) tracks completion and exceptional results.

For queued jobs that request cache synchronization, the worker filters duplicate mappings under the lock.
Rust uses a copy of the buffer fields and, for control-list jobs, a borrow of the active command record.
With the existing D4 policy enabled, the worker skips buffers with no CPU mapping history. A mapped driver allocation
qualifies as tile scratch only when its nonzero base matches the tile allocation or state address and neither
command list starts inside the buffer. The worker cleans that scratch once before use. Other mapped buffers
require both operations. Native code records skipped operations and performs the requested cache maintenance
after releasing the lock.

The [accelerator service](../../drivers/gpu/v3d_service.cpp) samples the clock and busy counters and publishes
the [utilization estimates](src/performance.rs) to IORegistry. The first sample establishes the baseline.
Each counter that moved backwards contributes zero. Renderer and tiler estimates both include control-list
time, which counts once toward the device total. The three integer percentages are capped independently at 100.

Run `bazelisk test //crates/driver-gpu:tests //tests/graphics:queue_c //tests/graphics:queue_rust`.
The [native GPU fixtures](../../tests/drivers/run_gpu_tests.sh) use the Apple silicon host. Buffer reuse,
cache visibility, live statistics and [recovery](src/recovery.rs) await the
[final Pi pass](../../docs/rust-retirement.md#display-gpu-and-media).
