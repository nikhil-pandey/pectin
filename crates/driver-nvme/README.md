# Pectin NVMe

The [controller](src/controller.rs) configures the two queue pairs. Startup and standalone admin commands share
the [synchronous admin queue](src/queue.rs). Each admin command has one owner through completion.
The native caller selects discovery, health sampling or a write cache operation. Rust builds and tags each
command. The [report adapter](src/ffi/reports.rs) takes the scratch page address from the native owner
and submits both Identify commands through the same admin queue. Each has a two-second deadline.
The [Identify reader](src/identify.rs) saves all 4,096 bytes before decoding controller fields. For a
namespace it updates the block count first and only saves the page if the sector size is valid.

The [SMART log](src/smart.rs) retains the complete 512-byte snapshot. A failed read keeps the previous
bytes and summary but marks the log unavailable until a successful refresh. The 30-second sampling
interval starts before the attempt. The driver checks the reset flag and supplies the load barrier
after a successful command. Rust reads each DMA byte separately, then decodes the saved copy.
Only fresh samples update the registry. The [SMART adapter](src/ffi/smart.rs) checks the IOKit argument
layout, decodes packed fields byte by byte and returns the IOKit status. The driver retains the IOKit
objects and performs user-space copies after releasing the disk lock.

Controller capability decoding checks the 4 KiB page requirement with the doorbell stride and timeout.
Startup polls status every 100 µs. Shutdown uses 1 ms intervals and the controller's reported exit time
rounded up to milliseconds, bounded to 5–60 seconds. Both check readiness before the deadline on each poll.

[Host memory](src/host_memory.rs) limits the drive's preferred allocation to the configured cap and the
descriptor count to one list page. A partial allocation that meets the reported minimum can be offered.
Otherwise Rust releases the chunks before the next attempt at half the chunk size. The
[buffer owner](src/ffi/host_memory.rs) translates `drivers/storage/nvme/nvme_bcm2712.cpp` at `30146a4f`.
It uses the [IOKit DMA library](../kernel-iokit/src/storage_ffi.rs) directly for the write-combined list page
and device-only chunks. It writes each descriptor as a 64-bit bus address, a 32-bit page count and a reserved
zero word. Set Features follows the descriptor store barrier. Recovery reuses the allocation with the return
bit set. Retirement releases the chunks in order before the list.

## Ordinary I/O

[Mapped requests](src/request.rs) use the [shared block library](../driver-block/src/block.rs) for individual
and buffered transfers. The [native driver](../../drivers/storage/nvme/nvme_bcm2712.cpp) checks mapping
eligibility and retains each IOKit descriptor until its final use. It prepares a bounce mapping if the original
buffer cannot be mapped directly. Buffered writes copy in before submission. Buffered reads copy out after
successful completion. Both reuse the bounce mapping from offset zero.

A larger direct request can submit up to eight commands per doorbell. Only the first claim waits for a slot.
Each slot has its own physical region page list. The [adapter](src/ffi/request.rs) writes the list before the
native store barrier. The [queue](src/io.rs) tags private commands and submits the batch under the native IRQ
lock. All commands share one deadline. Reads synchronize the entire range before releasing the slots. Release
the whole batch before retrying a failed read as a single command, with its usual retry allowance. The byte
count stops at the first unrecovered failure. Writes, flushes and deallocations never retry.

When a blocking claim finds a pending reset, the driver drains the outstanding slots and takes both
queues offline under the I/O lock. [Recovery](src/controller.rs) calls the same Rust startup sequence as
registration. Once the queues are online, it returns any existing host memory buffer to the controller.
The [adapter](src/ffi/io.rs) keeps the driver as the callback context across this sequence. The driver
publishes the result, wakes blocked callers and resumes the original slot attempt before dropping the lock.
If startup or the host memory command fails, the driver goes offline and the claim fails.

[Block service methods](src/ffi/media.rs) use the native controller lookup on each query and issue the same
Rust flush command as raw I/O. The driver verifies the 26B131 slot numbers and overrides the two default
cache methods after installation. The [fixture](src/ffi/media/tests.rs) uses the same slot declarations
with Rust methods. It checks 16 combinations of attachment, presence, cache support and block count.

[Trim](src/trim.rs) and raw I/O share an auxiliary DMA page. The controller that published a range list keeps
that page reserved through command submission, including a failed slot claim. The native driver performs the
raw copies and barriers and returns the page after the last chunk or first failure.

## Completion ownership

The admin and ordinary I/O queues share a [deadline and wait loop](src/queue.rs). The kernel clock
supplies uptime and converts nanoseconds to absolute ticks. Admin commands keep their individual
timeouts. Ordinary submissions have one five-second deadline per batch. A completed command wins
at the deadline. A wake without a completion checks the original deadline before waiting again.

The [admin waiter](src/ffi/admin.rs) checks the phase before sleeping, again under the IRQ lock if no
interrupt is pending, and once more after waking. The native owner copies the result before acknowledging
the entry. An ordinary [I/O waiter](src/ffi/io.rs) checks the atomic slot result before the first lock
and after each wake. A retry can therefore proceed straight to the IRQ lock.

The interrupt handler and a waiting thread call the same [completion drain](src/io.rs) under the IRQ lock.
The [native callbacks](native/nvme.hpp) read each volatile entry behind the phase and data barriers, publish
the cursor, verify the complete tag and wake the matching slot. Rust advances the cursor from copied fields
and acknowledges each nonempty drain once. It never borrows the live cursor. The waiter holds the IRQ lock
through the drain and the subsequent slot check, including registration of a sleep if needed. Only the
interrupt handler calls `pectin_nvme_reap` from C++.

[Polled I/O](src/polled.rs) checks the request before the native caller selects its lock mode. With interrupts
enabled the caller holds the I/O lock until completion. During a panic that lock can belong to a stopped CPU.
The poller then uses the live queue without waiting. It shares the mapped request builder, uses the first PRP
list page and acknowledges each completion before checking its tag. Other tags can belong to stopped threads.
A successful read synchronizes its bytes before advancing the request. The driver clears the busy flag and
drops any lock before invoking the completion callback. [P073](../../docs/issues/open/073-nvme-polled-completions.md)
tracks whether the interrupt consumer can run during polled I/O.

## Host coverage

The [Rust cases](src/tests.rs) cover command words, shutdown, host memory, physical page lists, completion
status and retries. The [controller cases](src/tests/controller.rs) check startup failures, Identify and SMART
reports, queue wrap and polled completions. They include the controller assignments and successful, cached,
failed and retried SMART samples from `nvme_host_test.cpp` at `594a223f`.
The [SMART cases](src/ffi/smart/tests.rs) exercise the production decoder with kernel argument records
and unaligned inputs. The single-range Unmap and startup cases check command words in the queues after
tagging, with synchronous completions and a zero deadline. These cases and the polled queue checks replace
the remaining native workload at `bd8b3bac`. The [native header](native/nvme.hpp) and Rust adapter check
the controller, log and IOKit argument layouts at compile time.

Run `bazelisk test //crates/driver-nvme:tests //crates/driver-storage:tests` for the existing host workloads.
Keep the [freestanding instruction checks](../../kernel/interfaces/build.py) enabled. Initializing the batch
with a nonzero result or copying a returned polled request or SMART summary can pull in a
[copy that uses x18](../../docs/issues/fixed/100-nvme-command-copy.md). Initialize these records in place.
Verify live controller reset, sustained I/O, trim and completion ownership in the
[final Pi pass](../../docs/rust-migration.md#final-pi-verification).
