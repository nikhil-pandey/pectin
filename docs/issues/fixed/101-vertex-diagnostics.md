# P101 · Draw diagnostics read unwritten vertex fields

[Tracker](../README.md) / [Fixed](README.md) · Metal · Inherited from C · Seen at `288b9aa` · Fixed in `5e98037`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Pending |

On December 29, 2026, review of [the Metal draw path](../../../graphics/metal/device.m) on Linux ARM64
found two diagnostic reads in `_rvDraw`. [P038](../fixed/038-rejected-vertex-uv.md) initialized the first
UV pair for compositor bounds. A rejected vertex can still have unwritten position, second UV and color
fields. The validity mask correctly marks it unusable.

At `288b9aa`, for triangles and strips, the first draw logged for a pipeline formats the first six vertices without
checking their validity. The optional trace reads the first vertex even if truncating an incomplete
index leaves no complete indices. It checks the count for vertex two but bypasses the validity mask for
both vertices. Formatting requires an active WindowServer log below its line limit and an open log file.
The diagnostics can therefore format indeterminate values. No device behavior has been verified.

## Host verification

On December 29, 2026, Clang 18.1.8 MemorySanitizer with origin tracking on ARM64 Linux checked
the retained C projection and the two extracted formatting expressions from `288b9aa`.
Three zero indices with base vertex zero produced valid diagnostics. With base vertex −1,
both expressions reported use of an uninitialized value. The summary also reported it at count zero.
The [projection interface](../../../crates/graphics-metal/native/projection.h) at `057a8de` promises
only the first UV pair for rejected slots. The logging code must respect that boundary.

At `5e98037`, the draw summary checks the count before accessing the mask and the mask before
accessing either vertex. The per-vertex trace prints only the slot and its validity for a rejection.
The original projection, vertex contents and compositor bounds remain unchanged.

The paired MemorySanitizer run used the original projection and both log formats. It covered empty
draws, draws shorter than three vertices, independent rejection of slot zero or two and valid draws.
All 78 corrected cases ran without warnings. The 21 previously defined cases matched byte for byte.
All 57 remaining cases had reported uninitialized reads before the fix.

## Pending verification

Repeat both diagnostics on the reference Pi in the final WindowServer pass. Check the first UV bounds
for rejected slots and compare the valid vertex logs.
