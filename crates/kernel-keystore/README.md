# Pectin kernel keystore

The [startup service](src/ffi/store/session.rs) publishes the board identity, waits for a verified startup disk
and selects the persistent or in-memory store once per boot. The [IOKit service](src/ffi/store/publication.rs)
uses the release's five IOService slots. The [EAN entry points](src/ffi/store/api.rs) serve redirected XNU
calls. NVRAM accesses the same store through Rust. See [key storage](../../docs/keystore.md) for disk selection.

## Journal

Offsets are measured in 4 KiB pages from the start of the partition. Pages 0 and 1 hold CRC32-protected metadata
copies A and B. Slot `s` starts at page `2 + 36*s` for `s` from 0 through 5. Each 144 KiB slot can hold a
140 KiB xART image. The remaining space is reserved.

1. For a write, choose a slot referenced by neither metadata copy. Write the image and synchronize the cache.
2. For writes, swaps and erases, overwrite the older metadata copy with the next generation and synchronize again.
3. Update the in-memory state only after the commit succeeds. An I/O error returns `kIOReturnIOError`, leaves
   the committed state in memory and disables disk writes for the rest of the boot.

Recovery selects the newest valid metadata copy whose referenced images all pass CRC32 verification.
The [Darwin fixture](src/nvstore_host.rs) builds the same store with simulated media, locks and registry entries
using `bazel build //crates/kernel-keystore:nvstore_host` on Apple silicon.
