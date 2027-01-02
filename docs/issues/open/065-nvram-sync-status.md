# P065 · NVRAM sync reports success after a failed store write

[Tracker](../README.md) / [Open](README.md) · NVRAM · Upstream `29231b6` · Seen at `74ba3e3`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Pending |

When the store is persistent, [the controller](../../../crates/driver-nvram/src/controller.rs) snapshots the bank
and calls `pectin_kernel_keystore::write` for `NVRM`. Its `sync` method reports an allocation failure for the snapshot,
and preserves the original success return after the write. An [EAN I/O failure](../../../crates/kernel-keystore/src/ffi/store/transaction.rs)
leaves the previous image in memory and makes the store read-only for that boot.

On December 28, 2026 (UTC), inspection of the translated kernel matching the
[26B131 digest and slot map](../../../kernel/interfaces/26B131.json) found two calls to controller slot 272
after slot 276. At `0xfffffe000a765d2c` and `0xfffffe000a769ffc`, the callers accept success or
`kIOReturnUnsupported` and take a separate path for other results. A failed save could therefore appear complete
to macOS.

On the same day, a temporary ASan/UBSan probe on Apple silicon running macOS 27.3 (26C62) called the
`74ba3e3` controller's `write` and `sync` directly against the [file-backed store](../../../crates/kernel-keystore/src/nvstore_host/disk.rs).
It seeded a 16 KiB `NVRM` image filled with `0x41`, then tried to replace it with `0x42` on separate copies
of the [GPT fixture](../../../tests/drivers/run_nvstore_tests.sh). Each run compared all 16 KiB through EAN
immediately and again after reopening the file in a fresh process.

| Write failure | EAN result | Controller sync | EAN image on both reads |
| --- | --- | --- | --- |
| None | Success | Success | `0x42`, update 2 |
| Data (`FAIL_AT_WRITE=1`) | `kIOReturnIOError` | Success | `0x41`, update 1 |
| Metadata (`FAIL_AT_WRITE=2`) | `kIOReturnIOError` | Success | `0x41`, update 1 |

Both failures published `PectinNVMode=persistent-readonly`. The live controller bank still held `0x42`.

## Next check

On the 8 GB Pi 5 running 26B131, trace whether macOS retries or reports a failed sync. Check the intended
persistence contract before changing the status. The controller starts from the
[device-tree bank](../../../kernel/pack.py) on each boot.
