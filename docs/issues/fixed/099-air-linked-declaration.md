# P099 · AIR linking could reuse a replaced declaration

[Tracker](../README.md) / [Fixed](README.md) · Lifetime · Inherited from C · Fixed at `685e7ff`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

At `d45e1ed`, the native visible-function linker retained the destination declaration across
`LLVMLinkModules2`. An incoming module can supply both the requested function and a definition with
the destination declaration's name. A successful link can then replace the declaration. Reading its
type or deleting it through the old handle is unsafe.

The [Rust linker](../../../crates/graphics-air/src/llvm/translate/link.rs) checks the live destination
functions before inspecting the declaration. If the original declaration has disappeared or acquired a
body, translation stops with the existing `modules do not link` diagnostic. The enclosing loop reads
metadata again after each edit and leaves newly appended references for the next pass.

## Verification

On December 29, 2026, a paired LLVM 23 check on Azure Linux 3.0 ARM64 linked a module containing one
renamed definition into a caller with an external declaration. The declaration kept its identity and
had zero blocks. Adding a definition with the declaration's name also linked successfully, but the
destination lookup returned a different function with one block.

At `685e7ff`, the production translator accepted the first case and rejected the second, including with
a short diagnostic buffer. For 320 other inputs, 664 translations matched the earlier implementation
across 3,611,632 bytes. These checks establish the handle lifetime and diagnostic behavior on the host.
The signed Metal plug-in and application workloads remain part of the final Pi pass.

## Next check

Repeat the paired case when changing LLVM. Inspect the live destination list after each link and
confirm that a replaced declaration cannot reach type checking, use replacement or deletion.

## Code and checks

- [Translation loop](../../../crates/graphics-air/src/llvm/translate.rs)
- [Retained C implementation](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/compiler/air2nir.c)
- [AIR build and comparison workloads](../../../crates/graphics-air/README.md)
