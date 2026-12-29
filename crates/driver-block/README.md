# Pectin block operations

[Block requests](src/block.rs) and [SD partition inspection](src/gpt/card.rs) share the same safe Rust library.
The [storage driver](../driver-storage/) uses the request and partition logic. The [SD controller](../driver-sdhci/)
uses the same physical segment type for its ADMA2 descriptors. Neither controller passes its locks or hardware
mappings to this library.

The request alignment rules retain the Project Malum credit in [block.rs](src/block.rs). The original C++ paths
remain in [drivers/storage](../../drivers/storage/) for upstream comparisons.

Run `bazelisk test //crates/driver-storage:tests //crates/driver-sdhci:tests` to include the GPT snapshot and checksum
cases alongside the native and Rust driver fixtures.
