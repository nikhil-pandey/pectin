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

The response begins with the tree length and serial property name offset as little-endian 32-bit values,
then a one-byte flag recording removal of the utility node. The serialized tree follows. Each subsequent
record gives the value offset and unpadded length as two little-endian 32-bit values followed by a NUL-terminated
UTF-8 property path. The packer checks offsets before generating Stage 1 instructions.

Zero-filled placeholders consume space in the boot image only if they survive the board edits. The tree must
fit between the tree and boot argument addresses. Truncated values and missing alignment bytes are errors.

## Comparison

Run `bazelisk test //crates/tools-device-tree:tests` for the translated [tree](src/tree/tests.rs) and
[bridge](src/usb/tests.rs) cases. Keep the Python tests and [runtime verifier](../../tests/runtime.py) independent.
For a local comparison, import [reference.py](reference.py) with the repository root, `platform/device-tree`
and this directory on the Python path. Pass the same template, seed and packer inputs to both builders.
Compare the tree bytes, entire property index, serial offset and removal flag before booting a new image.
