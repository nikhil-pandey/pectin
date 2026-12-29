# P101 · Draw diagnostics read unwritten vertex fields

[Tracker](../README.md) / [Open](README.md) · Metal · Inherited from C · Seen at `288b9aa`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

On December 29, 2026, review of [the Metal draw path](../../../graphics/metal/device.m) on Linux ARM64
found two diagnostic reads in `_rvDraw`. [P038](../fixed/038-rejected-vertex-uv.md) initialized the first
UV pair for compositor bounds. A rejected vertex can still have unwritten position, second UV and color
fields. The validity mask correctly marks it unusable.

For triangles and strips, the first draw logged for a pipeline formats the first six vertices without
checking their validity. The optional trace reads the first vertex even if truncating an incomplete
index leaves no complete indices. It checks the count for vertex two but bypasses the validity mask for
both vertices. Formatting requires an active WindowServer log below its line limit and an open log file.
The diagnostics can therefore format indeterminate values. No device behavior has been verified.

## Next check

Check the log arguments with MemorySanitizer for a rejected first or third vertex, zero complete indices
and a fully valid draw. Verify count and validity before formatting, preserve the output for valid vertices
and recheck the first UV bounds correction. Include both diagnostic paths in the final WindowServer pass.
