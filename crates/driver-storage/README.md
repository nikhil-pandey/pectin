# Pectin block storage

[Shared requests](../driver-block/src/block.rs) split SD and NVMe transfers into chunks. SD tries aligned physical segments
when the live controller supports ADMA2. A failed direct transfer still gets its buffered attempt. Writes copy
into the bounce buffer before transfer. Reads copy out after a successful transfer. The completion byte count
includes only chunks that finish both operations. The [NVMe driver](../driver-nvme/README.md) calls the chunk
loop directly for buffered and raw I/O. Its native mapping check still uses `pectin_storage_direct`.

The [Apple block provider](src/apple_block.rs) binds the retained IOBlockStorageDriver to its whole-disk
IOMedia after finding the USB device and validating the geometry. It rechecks attachment and activity
before each request. A successful prepare always pairs with completion, including on short transfers or
I/O failure. Reads copy only fully returned chunks. Each descriptor covers at most 256 KiB and uses the
same 4 KiB alignment as the original provider. The startup probe owns discovery and the first reads.
The store lock serializes access after publication. The [keystore](../kernel-keystore/src/ffi/store/provider.rs)
links this provider directly through the `apple_block` library. The separate native storage archive serves
boot media and firmware callers. Only NVMe and SD still need native raw-sector methods.

The [portable block cases](../driver-block/src/block/tests.rs) verify alignment and geometry directly.
The [media fixture](../driver-nvme/src/ffi/media/tests.rs) also checks the installed IOBlockStorageDevice
methods, return codes and output pointers. The [request fixture](../kernel-iokit/src/segment/tests.rs)
walks whole, split and clipped descriptors through their own `getPhysicalSegment` slots, including the
`kIOMemoryMapperNone` requirement on wrapped descriptors.

The [startup cases](src/firmware/tests.rs) cover the Stage 1 handover, firmware parsing, selector precedence,
root-matching XML, partition selection and header targets. [Firmware](src/firmware.rs) calculates the mapping
range and checks each HDMI DMA request against the live DMA channel mask. The
[native caller](../../drivers/storage/boot_device.cpp) reads the uncached firmware pages one word at a time,
issues the load barrier and releases the temporary mapping. It retains the IOKit objects while
[Rust](src/boot.rs) checks both existing root selectors and builds the NUL-terminated dictionary.
The [local startup suite](../../tests/drivers/run_bootdev_tests.sh) supplies real firmware and invokes the
[SDHCI inspector](../driver-sdhci/src/ffi/inspect.rs) through the [Rust disk probe](../driver-sdhci/src/bootdev_host/disk.rs).
The original C++ startup
parser and partition comparison are available at `1d1bf1e6`.

## Inspecting SD startup media

[Card inspection](../driver-block/src/gpt/card.rs) owns partition classification and the optional GPT header repair.
The [SD controller](../driver-sdhci/src/ffi/inspect.rs) submits reads and writes directly under the same
[slot lock](../../drivers/storage/sdhci/sdhci_bcm2712.cpp). It borrows only initialized sectors and releases
each borrow before the next transfer. The prefix can use DMA. The backup read into the middle of the buffer
uses programmed I/O. After an attempted header write, classification uses the prefix read back from the
card, even if the write reported failure.

The [native adapter](../driver-sdhci/native/card_layout.hpp) copies the validated 512-byte header from the last
scratch sector into the primary position just before submission. Both a Rust slice copy and a byte loop linked
a freestanding `memcpy` that uses the kernel's reserved `x18` register.

Run `bazelisk test //crates/driver-storage:tests //crates/driver-sdhci:tests //crates/driver-nvme:tests`
for the existing host workloads.
Physical DMA, card removal and recovery remain in the [final Pi pass](../../docs/rust-migration.md#final-pi-verification).
