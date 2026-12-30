# P131 · Compute pipeline refusals share a diagnostic buffer

[Tracker](../README.md) / [Open](README.md) · Metal · Seen at `3b4a9627`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

On December 30, 2026, review of [device.m](../../../graphics/metal/device.m) for the 26B131 build found a
shared 160-byte buffer in `rv_cs_desc_refusal`. Dynamic library and stage input checks write into that
buffer. The caller, `rvNewCSWithDescriptor:error:`, passes the returned pointer to `rv_make_error`.
Concurrent descriptor requests could overwrite the first message before the error object copies it.
The same storage is present in the original implementation and the selector calling Rust.

This is a source inspection on Linux ARM64. No concurrent failure was observed.

## Next check

Check whether the descriptor entry points serialize independent requests. On the Mac, issue simultaneous
requests with different invalid descriptors under ThreadSanitizer and compare each returned error with its
serial result. If the writes overlap, give each request its own storage. Repeat on the reference Pi during
the final application checks.
