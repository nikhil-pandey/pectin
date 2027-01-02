# P086 · Mesa shifts a packet byte past the signed integer limit

[Tracker](../README.md) / [Open](README.md) · GPU diagnostic · Upstream integration · Seen at `ee0ab1a`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

The GPU diagnostic validates the first clear pass through `mf_validate_submit`, `walk_cl` and Mesa’s
`v3d_field_iterator_next`. In Mesa 26.3.2, `src/broadcom/cle/v3d_packet_helpers.h:58` in `__gen_unpack_uint`
shifts a byte with value 255 left by 24 bits. C promotes the byte to signed `int`. The result exceeds
`INT_MAX` before it reaches the 64-bit unsigned accumulator. The header matched the pinned archive byte for byte.

## Mac verification

On December 28, 2026, on Apple silicon running macOS 27.3 (26C62), Apple Clang 21 instrumented the native
launchers and command decoder with ASan and nonrecovering UBSan. Both the C reference and Rust diagnostic
aborted with status 134 at the same shift during `--offline`, with and without `--dump`, before and after
the direct Rust V3D calls in `ee0ab1a`. Instrumenting only Mesa’s `src/broadcom/cle/v3d_decoder.c` with
`-fsanitize=undefined -fno-sanitize-recover=all` and linking the UBSan runtime reproduced both aborts.

The standard graphics suite builds the shared decoder without sanitizers. Both launchers produced identical
logs and 11 matching CLIF files, or 12 with the AIR pipeline. The focused Bazel sanitizer suite does not build
that decoder. The offline runs established output parity and did not exercise a live GPU.

## Next check

Check a Mesa correction that performs the shift in unsigned arithmetic. Repeat both offline runs with
nonrecovering UBSan on the decoder. Require successful validation and identical logs and CLIF files.

## Code and checks

- [Pinned Mesa archive](../../../third_party/mesa/build.sh)
- [Diagnostic build](../../../crates/tools-gpu-test/native/build.sh)
- [Command validation](https://github.com/nikhil-pandey/pectin/blob/9d15ab384fde7e73fb19cb318de6970b9757e527/tests/graphics/command_decoder.c)
- [Offline comparison](../../../tests/graphics.sh)
