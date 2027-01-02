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

The request alignment rules retain the Project Malum credit in [block.rs](src/block.rs).

The [command, copy failure, transfer capacity, alignment and geometry cases](src/block/tests.rs) run directly
against this library. The [GPT cases](src/gpt/tests.rs) use an independent bitwise CRC to prepare media and
check repaired headers. See `tests/drivers/{block,partition}_host_test.cpp` at `3248f95e` for the original fixtures.

Run `bazelisk test //crates/driver-storage:tests //crates/driver-sdhci:tests //crates/driver-nvme:tests`
for the shared block cases, GPT checks and driver fixtures.
