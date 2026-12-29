# Pectin block operations

[Block requests](src/block.rs) and [SD partition inspection](src/gpt/card.rs) share the same safe Rust library.
The [storage driver](../driver-storage/) uses the request and partition logic.
The [SD controller](../driver-sdhci/src/ffi/io.rs) runs the same chunk loop directly for regular and raw I/O.
Its [startup scan](../driver-sdhci/src/ffi/inspect.rs) uses the shared GPT parser and submits each transfer
through the same controller. The [NVMe driver](../driver-nvme/src/request.rs) uses the chunk loop directly
for buffered, raw and single-command requests. Its larger direct requests group up to eight commands per batch.

The segment walker lends its 128 slots to ADMA2 only while a direct transfer is active. That stack frame
returns before a failed transfer starts a buffered retry. The native adapter keeps the I/O mapping and
slot lock through both attempts.

The request alignment rules retain the Project Malum credit in [block.rs](src/block.rs). The original C++ paths
remain in [drivers/storage](../../drivers/storage/) for upstream comparisons.

The [command, copy failure and transfer capacity cases](src/block/tests.rs) run directly against this library.
The C++ workloads stay in [block_host_test.cpp](../../tests/drivers/block_host_test.cpp) and
[partition_host_test.cpp](../../tests/drivers/partition_host_test.cpp).

Run `bazelisk test //crates/driver-storage:tests //crates/driver-sdhci:tests //crates/driver-nvme:tests`
for the shared block cases, GPT checks and driver fixtures.
