# Pectin block operations

[Block requests](src/block.rs) and [SD partition inspection](src/gpt/card.rs) share the same safe Rust library.
The [storage driver](../driver-storage/) uses the request and partition logic.
The [SD controller](../driver-sdhci/src/ffi/io.rs) runs the same chunk loop directly for regular and raw I/O.
Its [startup scan](../driver-sdhci/src/ffi/inspect.rs) uses the shared GPT parser and submits each transfer
through the same controller.

The segment walker lends its 128 slots to ADMA2 only while a direct transfer is active. That stack frame
returns before a failed transfer starts a buffered retry. The native adapter keeps the I/O mapping and
slot lock through both attempts.

The request alignment rules retain the Project Malum credit in [block.rs](src/block.rs). The original C++ paths
remain in [drivers/storage](../../drivers/storage/) for upstream comparisons.

Run `bazelisk test //crates/driver-storage:tests //crates/driver-sdhci:tests` to include the GPT snapshot, checksum and repair
cases alongside the native and Rust driver fixtures.
