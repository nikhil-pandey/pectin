# P095 · Keep the HEVC buffer layout from using x18

[Tracker](../README.md) / [Fixed](README.md) · Build · Introduced in `a7016c8` · Fixed in `577ec4d`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

After the [HEVC library split](092-hevc-cargo-abort.md), the [driver build](../../../kernel/interfaces/build.py)
rejected `ldrb w18, [x16, #0x2]` in `hevc_commands.o`. XNU reserves x18. The
[native entry point](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/crates/hevc-commands/src/ffi.rs) received the layout in a stack temporary.
On success it called `memcpy` at offset `0x44` in `hfe_sizes` to copy the 44-byte result to the caller.
The freestanding copy routine used w18 in three instructions.

Freestanding builds now inline the [layout calculation](../../../crates/hevc-layout/src/lib.rs), so
`hfe_sizes` writes directly to the caller’s storage. Hosted builds, error handling and the driver instruction
check are unchanged. The [toolchain warning about reserving x18](../open/082-reserved-register.md) remains open.

## Verification

On December 29, 2026, ARM64 Azure Linux 3.0 reproduced the failure at `aed206d` with the synthetic KPI build.
With `577ec4d` that build linked all 27 Rust archives into the driver suite. The HEVC object retained all
three entry points without `memcpy`, x18 or unresolved symbols.

All nine focused Bazel checks passed. The same freestanding object was also linked directly into the
[layout comparison](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/hevc/layout_parity.c) and [command comparison](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/tests/hevc/commands_parity.c)
on the host. All eleven layout words matched on success, and failures left the output untouched.
All 60 register plans, 35,059 accepted FIFOs and 13,619 rejected FIFOs matched the C references.
The synthetic build cannot verify hardware submission. That remains part of the [Pi checks](../../rust-retirement.md#hevc).
