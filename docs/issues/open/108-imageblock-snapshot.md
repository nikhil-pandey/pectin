# P108 · Unchecked growth of the imageblock store list

[Tracker](../README.md) / [Open](README.md) · Compiler · Seen at `7f620c4`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Host only |

Before editing a shader, [the compiler](../../../graphics/compiler/mfcs.c) collects pointers to its original
imageblock stores. Both `lower_imageblock_flushes` and the new `cs_begin_flushes` assign the result of
`realloc` to the only pointer, then immediately write an entry. If allocation fails, that write uses a null
pointer. A failed resize also loses the previous allocation. No allocation failure was observed.

Check that the active path owns the list through the last edit, visits only the original stores in order
and releases the list on early exit. Preserve Mesa ownership of the instructions themselves. Check the
[existing flush fixture](../../../tests/graphics/test_imageblock_flush_nir.c) separately from the production path.
