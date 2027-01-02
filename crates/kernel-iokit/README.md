# Pectin IOKit interfaces

The kernel links `//crates/kernel-iokit` for [page ranges](../kernel-io-pages/src/lib.rs) and
[contiguous buffers](src/storage.rs). The [native callbacks](native/dma.hpp) prepare the descriptor,
obtain a physical segment and access its CPU mapping. Each successful preparation requires one
completion before release. A failed preparation only drops the descriptor.

[Storage descriptor lookup](src/segment.rs) follows the actual IOMemoryDescriptor vtable for each SD or
NVMe range, including polled NVMe. Both callers check slot 43 against the 26B131 bindings. The mapper
option stays at `0x800` so that a subdescriptor can clip its parent's range. This preserves
[Cam396's interface](https://github.com/Cam396/ProjectMalum/commit/0b2264c) from `drivers/storage/request.hpp`
at `0022adac`. The [Rust fixture](src/segment/tests.rs) covers 2 MiB transfers starting at three offsets,
512 KiB splits, clipped tails and nested descriptors, with an explicit end-of-buffer check.

The [NVRAM](../driver-nvram/src/controller.rs) and [RTC](../driver-rtc/src/controller.rs) services use
[the shared constructor](src/service.rs) in `//crates/kernel-iokit:registration` to initialize their
[classes](src/class.rs) under the same [XNU locks](src/registration.rs) as native services.
The registration target gives Rust direct access to these operations. Its XNU imports stay out of
`:dma`, which also supplies hosted device fixtures.

The [DMA paths](src/dma.rs) retain the lifetimes from `platform/bcm2712/dma.hpp` at `50c65be9`.
Both release the old allocation before checking the next request.

The [NVMe host buffer](../driver-nvme/src/ffi/host_memory.rs) links `//crates/kernel-iokit:dma` directly.
The Rust library shares descriptor operations without exporting native symbols. The default `native` feature
adds the C entry points, scanout allocation and kernel registration to the standalone IOKit build.

* NVMe queues, the SDIO bus, camera capture, HDMI audio and the display cursor use write-combined
  storage. The 36 MiB limit applies before rounding to 4 KiB. A missing or short physical segment
  stops allocation before mapping. Rust records the zeroed buffer before the system barrier.
* NVMe host memory requires a nonzero multiple of 4 KiB. This path requests the CPU mapping even if
  the segment is short. A valid mapping is zeroed, cleaned and invalidated before the final barrier.
  Only then does the driver publish its physical address and length for device use.

[Scanout](native/storage.hpp) uses the same callbacks. It retains the 16 KiB rounding, alignment check
and refusal to replace a live descriptor from `crates/driver-display/src/storage.rs` at `50c65be9`.
The system barrier precedes publication of the framebuffer address and size. The display driver
calls [clear_frame](src/storage_ffi.rs) directly through `:dma` under the HDMI lock. As in
`drivers/display/display_bcm2712.cpp` at `8f19ba29`, it clears only a valid, nonempty prefix and
completes the store barrier before shutting down the previous scanout.

Build or run `//crates/kernel-iokit:unit` for the [six DMA outcomes](src/dma/tests.rs) and existing
[scanout cases](src/storage/tests.rs). The [mapping fixture](src/mmio/tests.rs) covers empty and overflowing
requests, a page-crossing map, register widths and failed replacement. The shared library exposes
[Mapping::map](src/mmio.rs) for HDMI audio and keeps `Mapping::install` for precomputed windows
such as the fan controller's. SDHCI uses the same register accessors for both host controls.
Native clients still using precomputed pages keep their mapping callbacks.
Live device access and cache visibility await the final Pi pass.

## Shared display lock

[Lock publication](src/lifetime_mutex.rs) follows `platform/bcm2712/lifetime_mutex.hpp` at `d5565395`.
Audio and display use one [native pointer slot](../../platform/bcm2712/hdmi_access.hpp). A successful
compare-exchange publishes the lock for the boot. A competing creator frees only its private candidate.
Failed allocation retries the acquire load once. As of the
[mode setter](../driver-display/src/link_ffi.rs) port from `51663b3b`, both drivers acquire a Rust
guard and release it on the same thread. The display borrows its engine only under the guard.

## Class registration and logging

[Method tables](src/class.rs) preserve both Itanium prefix words. The OSMetaClass clone has 30 slots,
with the allocation override at index 21. The kernel constructor receives zeroed storage and installs
its own address point. Only then does Rust publish the private table in both the object and the
class record. The [fixture](src/class/tests.rs) checks allocation failure, constructor arguments,
all 32 table words and both published pointers.

[Registration](src/registration.rs) holds the optional OSKext recursive lock across a successful
OSMetaClass pre-load and its matching post-load. Acquiring the OSKext lock first follows the kernel's
lock order during concurrent driver registration. A failed pre-load releases it immediately.
The [RP1 service](../platform-rp1/src/service.rs) requires a successful pre-load before constructing its
class and checks the post-load result. The [Ethernet service](../driver-ethernet/src/registry.rs) still
attempts class construction when no load handle is available.

The freestanding ARM64 driver keeps the two native registration entry names and the Darwin logging
trampoline. The logger places all variadic words on the aligned stack before calling IOLog. The
[driver builder](../../kernel/interfaces/build.py) verifies the six kernel imports that previously
belonged to `kernel/runtime/iokit.cpp` at `4fcb5ab2`. Hosted clients do not bind kernel symbols.
