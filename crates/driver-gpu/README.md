# Pectin V3D driver

The [hardware driver](../../drivers/gpu/v3d71_hw.cpp) holds the buffer lock while Rust
[resolves addresses](src/memory.rs) and [checks job endpoints](src/submission.rs). Native code authorizes each
buffer and pins it until retirement. The [queue](src/queue.rs) tracks completion and exceptional results.

The driver reserves one extra page behind each buffer. Rust installs writable entries in forward order,
then writes the read-only scratch guard. An invalid physical run clears the installed prefix in reverse.
Teardown clears the guard and then the data pages in the same reverse order. Each entry uses a single
[volatile 32-bit store](src/ffi.rs). The driver publishes the edits behind a full system barrier before
making the buffer available or recycling its reservation.

The 128 KiB address index stores the one-based buffer slot for every 64 KiB group in a reservation.
Rust writes the index under the buffer lock, after registration. Teardown clears the entries before
returning the range to the arena. Containment uses the actual byte count in the native slot, excluding
the guard and any unused tail. Native code still authorizes every resolved slot.

When a scanout needs conversion, [Rust](src/submission.rs) searches in slot order for the retained
IOSurface pointer and the creating client. Recycled surface IDs cannot stand in for object identity.
The driver supplies one slot at a time under the buffer lock and keeps that lock through use.
The first matching source with enough row pitch and storage wins. The private buffer layout and all
IOSurface references stay in the driver.

The [mapping change flag](src/recovery.rs) stays in the driver state. All accesses use Rust byte
atomics. A writer publishes with release ordering after the page table barrier. The hardware queue
claims the flag with an acquire-release exchange before a flush. A failed flush republishes the flag,
and an edit made while the flush runs remains pending. The freestanding exchange uses the existing
Cortex-A76 LSE instruction. The native driver still owns MMU register access and timeout logging.

After an SMS reset, [recovery](src/recovery.rs) restores the MMU and interrupt registers only if
the reset completed. It forces a flush, timestamps the attempt, publishes availability and increments
the corresponding counter. A failed attempt blocks teardown and defers the next retry for one second.
The hardware lock covers the attempt. Buffer teardown reads the same atomic flag under the buffer lock.
Retirement returns the number of idle tile handles to release or the number to retain after a failed
reset. An unconfirmed reset also quarantines the borrowed reserve. The [host cases](src/tests.rs)
preserve the retry sequence and tile handles from `gpu_host_test.cpp` at `77bd9176`.

For queued jobs that request cache synchronization, the worker snapshots the pinned mappings into its existing
24-byte span slots under the lock. [Rust](src/submission.rs) compacts the array in submission order and returns
the skipped operation and byte counts. Only a retained span suppresses a later alias. A skipped mapping still
counts for every occurrence. Control-list jobs lend the active command record for this call.
With the existing D4 policy enabled, the worker skips buffers with no CPU mapping history. A mapped driver allocation
qualifies as tile scratch only when its nonzero base matches the tile allocation or state address and neither
command list starts inside the buffer. The worker cleans that scratch once before use. Other mapped buffers
require both operations. The worker marks newly cleaned scratch slots under the buffer lock, then performs
the requested cache maintenance after unlocking.

While rendering, the [queue](src/queue.rs) considers only the next job from the same owner. Binning requires
separate tile allocation and state addresses when the current job has binning work. Compute requires nonempty,
disjoint lists of private allocations. The worker checks the MMU before reserving either kind of work.
A prefetched binning job retires after its own render pass. A render/compute pair retires together, in sequence
order. The queue snapshot reports the requested job's outcome separately from the latest failed job's fault.
Native code holds the queue lock, publishes the completed sequence and wakes waiters at the original address.

The [accelerator service](../../drivers/gpu/v3d_service.cpp) lends its permanent client table, hardware
readers and service pointer to the [Rust reporter](src/report.rs). Registration establishes the baseline
before display discovery. The [fan worker](../driver-sensors/src/fan_driver.rs) then publishes the
[utilization estimates](src/performance.rs) to IORegistry every second regular poll. The shared
[mailbox readings](../platform-mailbox-channel/src/lib.rs) preserve all six exchanges in order.
The display owner supplies locked flip totals and a pointer to the independent atomic counters.
The GPU reporter reads [those counters](../driver-display/src/scanout/stats.rs) directly after unlock.
Each counter that moved backwards contributes zero. Renderer and tiler estimates both include control-list
time, which counts once toward the device total. The three integer percentages are capped independently at 100.

The service keeps the same 64 client slots. [Rust](src/performance.rs) registers and removes clients,
charges time and collects dirty counters. The reporter holds the lock while retaining the clients. It publishes
the retained snapshots and releases each client after unlocking. [Queue replies](src/queue.rs) report only
the requested prefix of the seven status words, with the wait result taken from the original queue snapshot.

Each [engine entry point](../../drivers/gpu/v3d_service.cpp) supplies its wire size and result type.
Rust validates the request and copies exactly that many bytes into an aligned native job, including
when the source is unaligned. The service submits that local record with the original owner.
Successful synchronous jobs may return a duration. Queued jobs require room for a sequence number.
Creation, surface import and framebuffer mapping check for three output words before acquiring a buffer.
Failures preserve the caller's output and capacity.

[Direct display requests](../driver-display/src/scanout/direct.rs) decode the first six scalar inputs before
any mapping or wait. The [native adapter](../driver-display/native/direct.hpp) owns the task references,
mapping, rollback and calls into the display. Rust packs the returned buffer and tint records.

The [screen mapping policy](src/submission.rs) decides whether to reuse a slot or request a physical
mapping. The driver holds the buffer lock through allocation and publication. A successful replacement
fills a private candidate before the driver publishes the physical address, handle, GPU address and
aligned size. A failed allocation preserves the previous slot and caller output.

One synchronization question remains open. At `36682034`, [`map_screen_buffer`](../../drivers/gpu/v3d71_hw.cpp)
updated the screen slots under `g.lock`. In the same file, `submit_tfu` checked the slots for presentation
statistics after releasing `g.lock` while still holding `g.hw_lock`. The local lock scopes alone do not
establish whether callers serialize these paths. Verify whether a replacement can overlap the statistics
read during the final Pi pass. This port retains both lock scopes and keeps live screen slots in C++.

The [Rust host workloads](src/tests.rs) cover memory, job validation, queue pairing and recovery.
[Allocation and submission](src/tests/allocation.rs) exercise fragmented arenas, mapping and input checks.
The address reuse case retains the 24,000 operations over 91 slots from `gpu_host_test.cpp` at `58379719`.
The same case exercises endpoint selection and ownership for slots 0, 8191 and 42. The display cases
preserve the six conversion slots and both distinct source pointers from `9d15ab38`.
[Job replies](src/tests/jobs.rs) preserve the unaligned batches, call counts, queue failures and
buffer publication cases from `gpu_host_test.cpp` at `d41d0f87`.
[Diagnostics](src/tests/diagnostics.rs) build the copy and compute requests and check timing, data patterns
and QPU instructions. The production driver does not run these diagnostics.

The [Rust page table cases](src/tests.rs) use the production volatile stores for all 4,096 split
positions, rollback, guard and cleanup. Completion cases exercise the full batch and snapshot path.

The [service](src/service.rs) claims registration once and publishes a fully initialized accelerator to the
statistics reader. The [IOKit boundary](src/ffi/service.rs) copies methods through the kernel crate, constructs
the instance and installs the task after superclass initialization. Only a started client reaches the reply slot.
The [Rust fixture](src/ffi/service/tests.rs) supplies allocation, construction, release and publication cases.
The [native declarations](native/service.hpp) check job layouts, reply codes and screen membership when compiling
the driver. Run `bazelisk test //crates/driver-gpu:tests` to exercise the hosted cases.

Buffer reuse, cache visibility, live statistics and [recovery](src/recovery.rs) await the
[final Pi pass](../../docs/rust-retirement.md#display-gpu-and-media).
