# P080 · Count only retained device tree values against the boot image slot

[Tracker](../README.md) / [Fixed](README.md) · Build · Found during port · Fixed in `338cbcf`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

The first Rust translation of [placeholder resolution](../../../crates/tools-device-tree/src/tree.rs) charged
every zero-filled value against the 512 KiB tree reservation. The packer can discard entire providers and
overwrite properties before serialization. The Python builder accepted a template with a 524,289-byte placeholder
on the old PCI provider. The initial port rejected it before the provider was removed.

Store the requested length, use one bounded zero slice for reads and check the serialized tree against the
slot after [board edits](../../../crates/tools-device-tree/src/board.rs). The unmodified 26B131 input also fits.

## Verification

A temporary host comparison matched all 74,464 bytes and 823 indexed properties for the discarded provider.
An overwritten placeholder also matched. A retained 524,289-byte value was rejected. The full image and
reference Pi checks are tracked [separately](../../rust-migration.md#graphics-drivers-and-boot-image).
