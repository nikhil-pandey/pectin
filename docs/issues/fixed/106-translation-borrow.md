# P106 · Use one pointer for a deferred translation job

[Tracker](../README.md) / [Fixed](README.md) · Compiler · Introduced in `0af9b88` · Fixed in `239ca26`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Host only |

The [native source callback](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) returns a pointer into the diagnostic array
in the worker's translation job. The [scheduler closure](../../../crates/graphics-compiler/src/render_ffi/variants.rs)
also captured the job mutably. That could invalidate the earlier array pointer before translation wrote
a diagnostic. Review identified the aliasing risk without an observed runtime failure.

The worker now takes one raw pointer before the source callback and passes it to both callbacks.
The worker keeps the job alive until publication copies the message. Immediate compilation already uses a
single native context. The production and comparison archives and pass and render fixture binaries built
locally. Recheck diagnostic contents and publication order with the deferred compilation workload.
