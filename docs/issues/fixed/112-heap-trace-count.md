# P112 · Read the Metal heap count under the cache lock

[Tracker](../README.md) / [Fixed](README.md) · Metal · Fixed in `fb6ade3`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Host only |

When tracing a texture allocation, [the Metal device](../../../graphics/metal/device.m) read the kept
texture count after `rv_heap_reuse` released the lock. Another allocator could then modify the same
cache during that read. A Rust implementation needs exclusive access while changing the cache.

The production helper now captures the count before unlocking and logs the copy afterward. A concurrent
allocation can no longer change the reported count between reuse and logging. The lock boundaries and GPU
release order are unchanged. ARM64 and Intel objects built with diagnostics disabled and enabled. The four
native reference objects matched the previous build byte for byte. No race was reproduced.
