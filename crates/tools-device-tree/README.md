# Apple device tree builder

The [26B131 packer](../../kernel/pack.py) runs this tool locally before assembling Stage 1. The
[parser and serializer](src/tree.rs) preserve property order, sibling order, duplicate sibling suffixes
and four-byte padding. [Board edits](src/board.rs) and the [USB bridge](src/usb.rs) operate on that same tree.
The [bridge attribution](../../docs/apple-usb.md#source-and-credit) applies to the Rust and Python versions.

## Packer interface

The packer sends 17 little-endian 64-bit fields in the order read by [main.rs](src/main.rs). Seven byte strings
follow, each prefixed by its little-endian 32-bit length. They carry the random seed, policy
bytes, product name, SoC name, boot UUID and both radio descriptors. The remaining bytes are the Apple template.
Keep this input and the output local.

The [CHRP v2 encoder](src/nvram.rs) creates a 16 KiB generation-one bank with the system partition at
`0x2000`. It computes each header checksum and the bank Adler-32 over the generation and everything after it.
Both `nvram-proxy-data` and `pectin-nvram-bank` receive those bytes because XNU consumes the first property.
Compare both copies with [empty_bank](../../platform/device-tree/nvram.py) when changing the layout.

Zero-filled placeholders consume space in the boot image only if they survive the board edits. The tree must
fit between the tree and boot argument addresses. Truncated values and missing alignment bytes are errors.

## Stage 1

The packer calls `stage1` for a tree with fixed identity. For OTP identity it appends the dynamic RAM flag
(`true` or `false`) and the decimal panic guard address. The [planner](src/stage1.rs) ports the property checks
and patch order from [kernel/pack.py](../../kernel/pack.py) at `3e0a65b`. It uses the serializer's index directly.

The reply starts with the tree length as a little-endian 32-bit value, one byte recording removal of the
utility node and the serialized tree. The remaining little-endian 64-bit values follow the order in the
[image builder](../tools-image-builder/README.md#layout-and-assembly).

1. Four byte offsets locate the USB bridge ranges, UART register, serial property **name** and firmware FDT.
2. The packed frequency precedes nine clock offsets. The EL3 armstub sets the counter prescaler for the 24 MHz
   rate expected by macOS, checks it against the 1 MHz system timer and records the actual rate in CNTFRQ_EL0.
   Stage 1 copies that rate to all nine fields, including with a stock 54 MHz armstub.
3. Only OTP identity adds four RAM settings followed by eleven identity and memory offsets.

Exit status 2 means a patch group failed validation. Only complete preceding groups accompany the tree.
This preserves the packer's write of `vma2_pi5.dt` after the first group succeeds, even if a later check fails.
The parent discards all output on other failures. Only a complete successful reply reaches assembly.

## Comparison

With no arguments the tool returns the full index. The header inserts the serial property name offset as
a little-endian 32-bit value between the tree length and removal flag. After the tree, each record gives the
value offset and unpadded length as two little-endian 32-bit values followed by a NUL-terminated UTF-8 path.

Run `bazelisk test //crates/tools-device-tree:tests` for the translated [tree](src/tree/tests.rs) and
[bridge](src/usb/tests.rs) cases. Keep the Python tests and [runtime verifier](../../tests/runtime.py) independent.
For a local comparison, import [reference.py](reference.py) with the repository root, `platform/device-tree`
and this directory on the Python path. Pass the same template, seed and packer inputs to both builders.
Compare the tree bytes, entire property index, serial offset and removal flag before booting a new image.
