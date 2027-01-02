# P108 · Unchecked growth of the imageblock store list

[Tracker](../README.md) / [Fixed](README.md) · Compiler · Seen at `7f620c4` · Fixed in `549d74b`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Host only |

Before editing a shader, [the compiler](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c) collects pointers to its original
imageblock stores. At `7f620c4`, both `lower_imageblock_flushes` and `cs_begin_flushes` assigned the result of
`realloc` to the only pointer, then immediately wrote an entry. If allocation fails, that write uses a null
pointer. A failed resize also loses the previous allocation. No allocation failure was observed.

At `549d74b` the [active pass](../../../crates/graphics-compiler/src/coarsen_ffi/passes.rs) began collecting
opaque handles in a Rust vector before editing. The cursor follows Mesa's original block and instruction
order. [Lowering](../../../crates/graphics-compiler/src/compiler/prepare.rs) consumes the vector, dropping it
on both success and early return. Mesa owns the instructions. Allocation failure follows the Rust allocator's
failure policy. The retained C comparison still uses the original allocation.

Both compiler architectures built and the [existing flush fixture](https://github.com/nikhil-pandey/pectin/blob/4f584496719239d68bc6c4fa3ec7067112b216d2/tests/graphics/test_imageblock_flush_nir.c)
linked on Linux ARM64. No fixture or allocation failure was exercised.
