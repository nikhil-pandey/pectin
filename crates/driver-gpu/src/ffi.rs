//! Boundary shared with native/*.hpp and the job and completion headers.
//! The driver owns all storage. No pointers or callbacks survive a call.
#![allow(
    unsafe_code,
    reason = "C linkage, native storage and synchronous hardware callbacks"
)]

use core::ffi::c_void;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::slice;

use crate::memory::{self, Arena, Bounds, BufferUse, PageRange, PhysicalRun, TOKENS};
use crate::performance::{self, BusyTime, ClientUsage, Clients, Utilization};
use crate::queue::{self, Batch, Counters, Exception, History, MAX_BUFFERS, Outcome, Work};
use crate::recovery::{self, MappingChanges, Overflow, Readiness, Recovery, Reserve, Retirement};
use crate::submission::{
    self, CachePlan, Commands, Conversion, DisplayMapping, Endpoints, Handles, Mapping,
    ScreenBuffer, SyncSpan,
};

#[repr(C)]
pub struct BufferTable<'a> {
    entries: &'a [u16; TOKENS],
    bounds: unsafe extern "C" fn(u16) -> Bounds,
    slots: u32,
}

const _: () = {
    assert!(size_of::<PageRange>() == 8 && align_of::<PageRange>() == 4);
    assert!(offset_of!(PageRange, end) == 4);
    assert!(size_of::<Arena>() == 12 && align_of::<Arena>() == 4);
    assert!(offset_of!(Arena, frontier) == 4 && offset_of!(Arena, lost) == 8);
    assert!(size_of::<PhysicalRun>() == 16 && align_of::<PhysicalRun>() == 8);
    assert!(offset_of!(PhysicalRun, bytes) == 8);
    assert!(size_of::<BufferUse>() == 2 && align_of::<BufferUse>() == 1);
    assert!(offset_of!(BufferUse, released) == 1);
    assert!(size_of::<Bounds>() == 16 && align_of::<Bounds>() == 8);
    assert!(offset_of!(Bounds, base) == 8 && offset_of!(Bounds, used) == 12);
    assert!(size_of::<SyncSpan>() == 24 && align_of::<SyncSpan>() == 8);
    assert!(offset_of!(SyncSpan, address) == 0 && offset_of!(SyncSpan, bytes) == 8);
    assert!(offset_of!(SyncSpan, post_sync) == 16 && offset_of!(SyncSpan, flags) == 17);
    assert!(offset_of!(SyncSpan, slot) == 18 && offset_of!(SyncSpan, base) == 20);
    assert!(size_of::<CachePlan>() == 16 && align_of::<CachePlan>() == 8);
    assert!(offset_of!(CachePlan, skipped_bytes) == 0 && offset_of!(CachePlan, skipped_syncs) == 8);
    assert!(offset_of!(CachePlan, count) == 12);
    assert!(size_of::<Work>() == 32 && align_of::<Work>() == 8);
    assert!(offset_of!(Work, commands) == 0 && offset_of!(Work, handles) == 8);
    assert!(offset_of!(Work, owner) == 16 && offset_of!(Work, count) == 24);
    assert!(offset_of!(Work, private_memory) == 28 && offset_of!(Work, compute) == 29);
    assert!(offset_of!(Work, cancelled) == 30 && offset_of!(Work, cache_sync) == 31);
    assert!(size_of::<queue::Overlap>() == 1);
    assert!(size_of::<queue::Status>() == 56 && align_of::<queue::Status>() == 8);
    assert!(offset_of!(queue::Status, submitted) == 0 && offset_of!(queue::Status, completed) == 8);
    assert!(
        offset_of!(queue::Status, last_failed) == 16
            && offset_of!(queue::Status, failed_jobs) == 24
    );
    assert!(offset_of!(queue::Status, queued) == 32 && offset_of!(queue::Status, paired) == 40);
    assert!(offset_of!(queue::Status, outcome) == 48 && offset_of!(queue::Status, fault) == 49);
    assert!(size_of::<ClientUsage>() == 40 && align_of::<ClientUsage>() == 8);
    assert!(offset_of!(ClientUsage, service) == 0 && offset_of!(ClientUsage, owner) == 8);
    assert!(offset_of!(ClientUsage, gpu_ns) == 16 && offset_of!(ClientUsage, last_ns) == 24);
    assert!(offset_of!(ClientUsage, dirty) == 32 && size_of::<Clients>() == 64 * 40);
    assert!(size_of::<BusyTime>() == 24 && align_of::<BusyTime>() == 8);
    assert!(offset_of!(BusyTime, cl_us) == 0 && offset_of!(BusyTime, csd_us) == 8);
    assert!(offset_of!(BusyTime, tfu_us) == 16);
    assert!(size_of::<Utilization>() == 3 && align_of::<Utilization>() == 1);
    assert!(offset_of!(Utilization, device) == 0 && offset_of!(Utilization, renderer) == 1);
    assert!(offset_of!(Utilization, tiler) == 2);
    assert!(size_of::<[u16; TOKENS]>() == 128 * 1024);
    assert!(size_of::<BufferTable>() == 24 && align_of::<BufferTable>() == 8);
    assert!(offset_of!(BufferTable, entries) == 0 && offset_of!(BufferTable, bounds) == 8);
    assert!(offset_of!(BufferTable, slots) == 16);
    assert!(size_of::<Endpoints>() == 24 && align_of::<Endpoints>() == 8);
    assert!(offset_of!(Endpoints, method) == 8 && offset_of!(Endpoints, first) == 12);
    assert!(offset_of!(Endpoints, second) == 16);
    assert!(size_of::<Exception>() == 16 && align_of::<Exception>() == 8);
    assert!(offset_of!(Exception, outcome) == 8 && offset_of!(Exception, fault) == 9);
    assert!(size_of::<History>() == 24 && align_of::<History>() == 8);
    assert!(offset_of!(History, expired_through) == 8 && offset_of!(History, next) == 16);
    assert!(size_of::<Batch>() == 24 && align_of::<Batch>() == 8);
    assert!(offset_of!(Batch, sequence) == 0 && offset_of!(Batch, partner) == 8);
    assert!(offset_of!(Batch, paired) == 16 && offset_of!(Batch, ok) == 17);
    assert!(offset_of!(Batch, cancelled) == 18 && offset_of!(Batch, fault) == 19);
    assert!(size_of::<Counters>() == 24 && align_of::<Counters>() == 8);
    assert!(offset_of!(Counters, last_failed) == 0 && offset_of!(Counters, failed_jobs) == 8);
    assert!(offset_of!(Counters, paired) == 16);
    assert!(size_of::<Outcome>() == 1 && size_of::<queue::Result>() == 2);
    assert!(align_of::<queue::Result>() == 1 && offset_of!(queue::Result, fault) == 1);
    assert!(size_of::<MappingChanges>() == 1 && align_of::<MappingChanges>() == 1);
    assert!(size_of::<Readiness>() == 1);
    assert!(size_of::<Recovery>() == 32 && align_of::<Recovery>() == 8);
    assert!(offset_of!(Recovery, unavailable) == 0 && offset_of!(Recovery, last_attempt) == 8);
    assert!(offset_of!(Recovery, completed) == 16 && offset_of!(Recovery, failed) == 24);
    assert!(size_of::<Reserve>() == 12 && align_of::<Reserve>() == 4);
    assert!(offset_of!(Reserve, address) == 4 && offset_of!(Reserve, bytes) == 8);
    assert!(size_of::<Overflow>() == 24 && align_of::<Overflow>() == 4);
    assert!(offset_of!(Overflow, count) == 16 && offset_of!(Overflow, borrowed) == 20);
    assert!(size_of::<Retirement>() == 8 && align_of::<Retirement>() == 4);
    assert!(offset_of!(Retirement, release) == 0 && offset_of!(Retirement, retained) == 4);
    assert!(size_of::<Commands>() == 28 && align_of::<Commands>() == 4);
    assert!(offset_of!(Commands, bin_end) == 4 && offset_of!(Commands, render) == 8);
    assert!(offset_of!(Commands, render_end) == 12 && offset_of!(Commands, tiles) == 16);
    assert!(offset_of!(Commands, bytes) == 20 && offset_of!(Commands, state) == 24);
    assert!(size_of::<Mapping>() == 1);
    assert!(Mapping::Invalid as u8 == 0 && Mapping::Reuse as u8 == 1 && Mapping::Map as u8 == 2);
    assert!(size_of::<ScreenBuffer>() == 16 && align_of::<ScreenBuffer>() == 8);
    assert!(offset_of!(ScreenBuffer, handle) == 0 && offset_of!(ScreenBuffer, gpu_va) == 4);
    assert!(offset_of!(ScreenBuffer, aligned_size) == 8);
    assert!(size_of::<DisplayMapping>() == 24 && align_of::<DisplayMapping>() == 8);
    assert!(offset_of!(DisplayMapping, physical) == 0 && offset_of!(DisplayMapping, buffer) == 8);
    assert!(size_of::<Conversion>() == 32 && align_of::<Conversion>() == 8);
    assert!(offset_of!(Conversion, source) == 0 && offset_of!(Conversion, owner) == 8);
    assert!(offset_of!(Conversion, size) == 16 && offset_of!(Conversion, pitch) == 24);
    assert!(offset_of!(Conversion, used) == 28);
};

/// # Safety
/// Lend an exclusive local arena snapshot and a distinct, aligned, writable hole
/// array with at least its first `used` elements initialized under the BO lock.
// SAFETY: memory.hpp supplies the lock-protected live prefix only.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpu_take_pages(
    arena: &mut Arena,
    storage: *mut PageRange,
    pages: u32,
    limit: u32,
) -> PageRange {
    // SAFETY: The native arena owns this initialized prefix, even when empty.
    let holes = unsafe { slice::from_raw_parts_mut(storage, arena.used as usize) };
    arena.take(holes, pages, limit)
}

/// # Safety
/// As for take_pages, with space for `capacity` entries and used <= capacity.
/// The returned range must no longer be in use by the device.
// SAFETY: memory.hpp retains the lock and passes the actual backing capacity.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpu_give_pages(
    arena: &mut Arena,
    storage: *mut PageRange,
    range: PageRange,
    capacity: u32,
) {
    // SAFETY: No references are formed to the uninitialized spare entries.
    let holes = unsafe { slice::from_raw_parts_mut(storage, arena.used as usize) };
    if let Some(hole) = arena.give(holes, range, capacity) {
        // SAFETY: give increments used only when an entry fits, and the
        // previous prefix borrow ended before this slot is initialized.
        unsafe { storage.add(arena.used as usize - 1).write(hole) };
    }
}

/// # Safety
/// The aligned page must be writable in the active V3D page table. Hold
/// the buffer lock and retain the mapping until the native publication barrier.
unsafe fn write_page(table: *mut u32, page: u32, value: u32) {
    // SAFETY: The caller confines the index to the live MMIO mapping. No
    // Rust reference is formed to device-visible memory. One store per PTE.
    unsafe { table.wrapping_add(page as usize).write_volatile(value) };
}

#[cfg(test)]
pub(crate) fn write_fixture_page(table: &mut [u32], page: u32, value: u32) {
    assert!((page as usize) < table.len());
    // SAFETY: The fixture owns this aligned word exclusively for the store.
    unsafe { write_page(table.as_mut_ptr(), page, value) };
}

/// # Safety
/// Under the buffer lock, supply a live aligned table covering the reservation
/// and a non-throwing descriptor provider valid through this call. Keep the
/// scratch page live until unmapping. Publish all edits before returning the
/// reservation or making a successful mapping available.
// SAFETY: install_buffer_locked reserves the data pages and one guard.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpu_populate(
    range: PageRange,
    length: u64,
    context: *mut c_void,
    next: unsafe extern "C" fn(*mut c_void, u64) -> PhysicalRun,
    table: *mut u32,
    scratch: u64,
) -> bool {
    memory::install(
        range,
        length,
        scratch,
        |offset| {
            // SAFETY: populate only asks for offsets below length.
            unsafe { next(context, offset) }
        },
        |page, value| {
            // SAFETY: install confines writes, rollback and the guard to range.
            unsafe { write_page(table, page, value) }
        },
    )
}

/// # Safety
/// Hold the buffer lock and supply the aligned live table with the buffer's
/// installed pages and guard. Publish the edits before recycling the range.
// SAFETY: destroy_bo_locked retains the mapping and reservation through return.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpu_clear_pages(table: *mut u32, first: u32, count: u32) {
    memory::clear(first, count, |page, value| {
        // SAFETY: clear walks only the caller's installed range in reverse.
        unsafe { write_page(table, page, value) }
    });
}

/// # Safety
/// Under the buffer lock, lend the initialized index exclusively with the
/// range from the arena and a valid buffer slot or -1 for retirement.
// SAFETY: The native owner zeroes the full index before any allocation and
// serializes all updates with lookup. The largest slot is below u16::MAX.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpu_index_pages(
    entries: &mut [u16; TOKENS],
    range: PageRange,
    slot: i32,
) {
    memory::index_pages(entries, range, u16::try_from(slot).ok());
}

impl BufferTable<'_> {
    /// # Safety
    /// The bounds reader must be non-throwing and valid for every slot below
    /// `slots`. Keep the table and its initialized index immutable until return.
    unsafe fn resolve(&self, address: u64, bytes: u64) -> Option<u16> {
        memory::resolve(self.entries, self.slots, address, bytes, |slot| {
            // SAFETY: resolve checks the one-based token before reading a slot.
            unsafe { (self.bounds)(slot) }
        })
    }
}

/// # Safety
/// Lend one initialized buffer-use record exclusively under the BO lock.
// SAFETY: The native entry remains allocated throughout the pin.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpu_pin(buffer: &mut BufferUse) -> bool {
    buffer.pin()
}

/// # Safety
/// Same as pin. The caller must finish the associated use before unpinning.
// SAFETY: Destruction, if requested, happens after the borrow ends.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpu_unpin(buffer: &mut BufferUse) -> bool {
    buffer.unpin()
}

/// # Safety
/// Same as pin. The caller is responsible for releasing the owner reference.
// SAFETY: The native caller frees an idle buffer only after return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpu_release(buffer: &mut BufferUse) -> bool {
    buffer.release()
}

// SAFETY: memory.hpp passes queue counts and client classification by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_gpu_queue_room(queued: u32, clients: u32, desktop: i32) -> i32 {
    i32::from(queue::room(queued, clients, desktop != 0))
}

/// # Safety
/// Lend two immutable queue projections under the lock. Supply a live
/// command record only for control lists and fully initialized handle
/// arrays. Only jobs backed entirely by private BOs may claim that flag.
// SAFETY: v3d71_hw.cpp clears each job and retains its pins through retirement.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpu_overlap(current: &Work<'_>, next: &Work<'_>) -> queue::Overlap {
    current.overlap(next)
}

/// # Safety
/// Under the queue lock, lend exclusive initialized history and counters,
/// an aligned array of `capacity` initialized exceptions and a separate
/// immutable record of the completed job or pair.
// SAFETY: completion.hpp supplies the compile-time capacity of its own array.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpu_finish_batch(
    history: &mut History,
    entries: *mut Exception,
    capacity: u32,
    batch: &Batch,
    counters: &mut Counters,
) {
    // SAFETY: The queue zero-initializes the array, including valid Pending
    // discriminants. Only this routine updates entries thereafter.
    let exceptions = unsafe { slice::from_raw_parts_mut(entries, capacity as usize) };
    history.finish(exceptions, batch, counters);
}

/// # Safety
/// Supply the same history and entries as finish_batch, held immutable during lookup.
// SAFETY: The queue lock covers both the history snapshot and array.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpu_snapshot(
    history: &History,
    entries: *const Exception,
    capacity: u32,
    sequence: u64,
    last_failed: u64,
) -> queue::Result {
    // SAFETY: completion.hpp lends the entire aligned exception array.
    let exceptions = unsafe { slice::from_raw_parts(entries, capacity as usize) };
    history.snapshot(exceptions, sequence, last_failed)
}

/// # Safety
/// The initialized mapping flag must stay live and exclusively use atomic
/// byte accesses. Publish only after the device-visible table store barrier.
// SAFETY: publish_page_edits issues dsb sy with the buffer lock held.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpu_publish_mappings(changes: &MappingChanges) {
    changes.publish();
}

/// # Safety
/// Pass the same live atomic flag as for publication.
// SAFETY: The worker checks the flag before reserving overlapping work.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpu_mappings_idle(changes: &MappingChanges) -> bool {
    changes.idle()
}

/// # Safety
/// Pass the live atomic flag and the synchronous non-throwing MMU flush.
/// The caller owns the controller exclusively during startup or holds the
/// hardware lock with the engine idle or stalled for a tile allocation.
/// The BCM2712 freestanding driver runs on Cortex-A76 with FEAT_LSE.
// SAFETY: v3d71_hw.cpp retains the hub mapping throughout mmu_flush_all.
// Its Cortex-A76 build already uses SWPALB to claim the pending byte.
#[cfg_attr(
    all(target_arch = "aarch64", target_os = "none"),
    target_feature(enable = "lse")
)]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpu_sync_mappings(
    changes: &MappingChanges,
    force: bool,
    flush: unsafe extern "C" fn() -> bool,
) -> bool {
    changes.synchronize(force, || {
        // SAFETY: The caller retains the hardware lock or startup ownership.
        unsafe { flush() }
    })
}

/// # Safety
/// Supply a live, non-throwing callback set for the mapped SMS register at
/// offset 0 (reset) or 0x400 (power). Keep the controller serialized.
// SAFETY: native/recovery.hpp lends its register and delay objects synchronously.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpu_transition(
    offset: u32,
    context: *mut c_void,
    write: unsafe extern "C" fn(*mut c_void, u32, u32),
    read: unsafe extern "C" fn(*mut c_void, u32) -> u32,
    delay: unsafe extern "C" fn(*mut c_void, u32),
) -> bool {
    if !matches!(offset, 0 | 0x400) {
        return false;
    }
    recovery::transition(
        offset,
        |reg, value| {
            // SAFETY: The checked register is mapped throughout this call.
            unsafe { write(context, reg, value) }
        },
        |reg| {
            // SAFETY: Poll the same register through the paired native reader.
            unsafe { read(context, reg) }
        },
        |us| {
            // SAFETY: The delay object stays live for the entire transition.
            unsafe { delay(context, us) }
        },
    )
}

/// # Safety
/// Lend the paired controller command and wait callback under the hardware lock.
/// The callback must stay live and must not unwind.
// SAFETY: recovery.hpp keeps its callable on the stack until return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpu_finish_writes(
    context: *mut c_void,
    command: unsafe extern "C" fn(*mut c_void, u32, u32) -> bool,
) -> bool {
    recovery::finish_writes(|value, busy| {
        // SAFETY: Only the two fixed controller commands are issued in sequence.
        unsafe { command(context, value, busy) }
    })
}

/// # Safety
/// Hold the hardware lock and supply the live atomic recovery record and
/// a synchronous, non-throwing microsecond clock.
// SAFETY: hw_usable_locked retains the driver state throughout the call.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpu_readiness(
    state: &Recovery,
    clock: unsafe extern "C" fn() -> u64,
) -> Readiness {
    state.readiness(|| {
        // SAFETY: The uptime KPI stays available while the engine is blocked.
        unsafe { clock() }
    })
}

/// # Safety
/// Under the hardware lock, supply the same atomic records as readiness and
/// sync_mappings, the actual SMS reset result, and synchronous non-throwing
/// callbacks. On success the core, hub and scratch page must be mapped.
/// The freestanding BCM2712 driver runs on Cortex-A76 with FEAT_LSE.
// SAFETY: reset_after_fault_locked keeps the mappings and driver state live.
#[cfg_attr(
    all(target_arch = "aarch64", target_os = "none"),
    target_feature(enable = "lse")
)]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpu_recover(
    state: &Recovery,
    reset: bool,
    changes: &MappingChanges,
    program: unsafe extern "C" fn(),
    flush: unsafe extern "C" fn() -> bool,
    clock: unsafe extern "C" fn() -> u64,
) -> bool {
    state.finish(
        reset,
        changes,
        || {
            // SAFETY: Only a completed SMS reset permits register access.
            unsafe { program() }
        },
        || {
            // SAFETY: The MMU has just been programmed under the same lock.
            unsafe { flush() }
        },
        || {
            // SAFETY: Uptime remains available on either reset outcome.
            unsafe { clock() }
        },
    )
}

/// # Safety
/// Supply disjoint initialized overflow and reserve records exclusively
/// under the hardware lock for the duration of this call.
// SAFETY: use_tile_reserve pairs the current job's record and the shared reserve.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpu_borrow_tiles(
    overflow: &mut Overflow,
    pool: &mut Reserve,
) -> bool {
    overflow.borrow(pool)
}

/// # Safety
/// Same as borrow_tiles. Report the actual device idle state. Only the
/// release prefix can be freed, after both borrows end.
// SAFETY: Native release runs only on confirmed idle, after this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpu_retire_tiles(
    overflow: &mut Overflow,
    pool: &mut Reserve,
    idle: bool,
) -> Retirement {
    overflow.retire(pool, idle)
}

/// # Safety
/// As for BufferTable::resolve. Supply immutable job fields and a synchronous,
/// non-throwing authorization callback for the same slots under the BO lock.
/// Queued jobs lend an exclusive initialized array and distinct count. Neither
/// callback may access them or retain the temporary handle output.
// SAFETY: v3d71_hw.cpp clears every queued job and lends only disjoint fields.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpu_endpoints(
    table: &BufferTable,
    endpoints: &Endpoints,
    owner: usize,
    authorize: unsafe extern "C" fn(usize, u16, bool, &mut u32) -> bool,
    handles: Option<&mut [u32; MAX_BUFFERS as usize]>,
    count: Option<&mut u32>,
) -> bool {
    let queued = match (handles, count) {
        (None, None) => None,
        (Some(entries), Some(count)) if *count <= MAX_BUFFERS => Some(Handles { entries, count }),
        _ => return false,
    };
    endpoints.validate(
        owner,
        |address, bytes| {
            // SAFETY: The lock protects both the index and the native BO table.
            unsafe { table.resolve(address.into(), bytes.into()) }
        },
        |owner, slot, display| {
            let mut handle = 0;
            // SAFETY: The contained slot remains live under that same lock.
            unsafe { authorize(owner, slot, display, &mut handle) }.then_some(handle)
        },
        queued,
    )
}

/// # Safety
/// Under the BO lock, lend the exclusive, aligned, initialized prefix of
/// the worker's span array, with count at most MAX_BUFFERS. Supply a
/// separate immutable PectinClJob for command jobs and null otherwise.
// SAFETY: The worker owns both arrays and selects only the active payload.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpu_cache_plan(
    spans: *mut SyncSpan,
    count: u32,
    commands: Option<&Commands>,
    d4: bool,
) -> CachePlan {
    // SAFETY: Only the initialized prefix is exposed. The worker keeps
    // the whole array live, including when the prefix is empty.
    let spans = unsafe { slice::from_raw_parts_mut(spans, count as usize) };
    submission::cache_plan(spans, commands, d4)
}

/// # Safety
/// Lend a local status, distinct from the IOKit scalar buffers. A wait supplies
/// a readable sequence and a query supplies null. For non-null output, lend
/// the writable prefix of up to seven words and its separate capacity field.
// SAFETY: The service has completed the query or wait and owns the scalar buffers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpu_queue_reply(
    status: &queue::Status,
    sequence: *const u64,
    done: bool,
    output: *mut MaybeUninit<u64>,
    count: &mut u32,
) -> i32 {
    if !output.is_null() {
        let length = (*count).min(7);
        // SAFETY: The caller supplies the capacity, including for short replies.
        status.write(unsafe { slice::from_raw_parts_mut(output, length as usize) });
        *count = length;
    }
    if sequence.is_null() {
        return 0;
    }
    // SAFETY: The wait validated two inputs. Preserve the service's read
    // after the output borrow ends, even if the scalar buffers overlap.
    let unfinished = (!done).then(|| unsafe { sequence.read() });
    status.wait_result(unfinished)
}

/// # Safety
/// The caller holds the client lock and lends the initialized 64-slot table
/// exclusively. The service remains live until removal under the same lock.
// SAFETY: track_client_add passes the original opaque IOService pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpu_register_client(clients: &mut Clients, service: *mut c_void) {
    performance::register(clients, service);
}

/// # Safety
/// Lend the same locked table exclusively before destroying the client.
// SAFETY: track_client_remove uses the service address as its owner token.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpu_remove_client(clients: &mut Clients, owner: usize) {
    performance::remove(clients, owner);
}

/// # Safety
/// Lend the initialized table exclusively under the client lock.
// SAFETY: account_gpu_time checks both the owner and duration before sampling the clock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpu_account_time(
    clients: &mut Clients,
    owner: usize,
    busy_us: u64,
    now_us: u64,
) {
    performance::account(clients, owner, busy_us, now_us);
}

/// # Safety
/// Lend the locked table exclusively and provide a disjoint batch with space
/// for all 64 snapshots. The callback must not unwind or reenter the table.
// SAFETY: publish_client_usage keeps the batch and all live services valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpu_collect_usage(
    clients: &mut Clients,
    batch: *mut c_void,
    capture: unsafe extern "C" fn(*mut c_void, *mut c_void, u64, u64),
) {
    performance::collect(clients, |slot| {
        // SAFETY: At most one capture per live slot. The native callback
        // retains the service before saving it for publication after unlock.
        unsafe { capture(batch, slot.service, slot.gpu_ns, slot.last_ns) };
    });
}

// SAFETY: The service supplies both counter snapshots and elapsed time by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_gpu_utilization(
    current: BusyTime,
    previous: BusyTime,
    elapsed_us: u64,
) -> Utilization {
    current.utilization(previous, elapsed_us)
}

// SAFETY: Only scalar addresses, lengths and the cached handle are copied.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_gpu_mapping(
    base: u64,
    bytes: u64,
    physical: u64,
    handle: u32,
    size: u64,
) -> Mapping {
    submission::mapping(base, bytes, physical, handle, size)
}

/// # Safety
/// Pass the original action, physical address and a distinct initialized
/// buffer result or null. Lend one writable candidate slot exclusively.
// SAFETY: map_screen_buffer holds the lock until publication and passes only
// local copies. No reference to the shared screen slots crosses the ABI.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpu_resolve_mapping(
    action: Mapping,
    base: u64,
    mapped: Option<&ScreenBuffer>,
    candidate: &mut MaybeUninit<DisplayMapping>,
) -> bool {
    action.resolve(base, mapped.copied(), |replacement| {
        candidate.write(replacement);
    })
}

// SAFETY: Only a 32-bit IOSurface pixel format crosses the ABI.
#[unsafe(no_mangle)]
extern "C" fn pectin_gpu_needs_conversion(format: u32) -> bool {
    submission::needs_conversion(format)
}

/// # Safety
/// Hold the buffer lock and retain the requested surface through selection
/// and use. Supply the active slot bound and a non-throwing snapshot reader
/// valid for every slot below it. No pointer is dereferenced or retained.
// SAFETY: find_conversion_locked lends a single initialized slot at a time.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpu_find_conversion(
    end: u32,
    source: *const c_void,
    owner: usize,
    width: u32,
    height: u32,
    read: unsafe extern "C" fn(u32) -> Conversion,
) -> u32 {
    submission::find_conversion(end, source, owner, width, height, |index| {
        // SAFETY: The search requests only indices in the locked prefix.
        unsafe { read(index) }
    })
    .unwrap_or(end)
}

/// # Safety
/// For a valid request, lend the readable wire prefix and a disjoint,
/// writable local job of the requested size. Input may be unaligned.
unsafe fn prepare_job(
    input: *const u8,
    size: usize,
    job: *mut u8,
    required: usize,
    queued: bool,
    output: bool,
) -> bool {
    if !submission::submit_valid(!input.is_null(), size, required, queued, output) {
        return false;
    }
    // Keep the byte copy local. The freestanding memcpy can use x18.
    for offset in 0..required {
        // SAFETY: The checked input covers the job. Both byte pointers
        // are in bounds and the native local does not alias the request.
        unsafe { job.add(offset).write(input.add(offset).read()) };
    }
    true
}

/// # Safety
/// Supply the IOKit request and a local job as specified by prepare_job.
/// The wire job must consist of initialized integer fields without padding.
// SAFETY: The typed engine adapter supplies sizeof(Job) and distinct storage.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpu_prepare_job(
    input: *const u8,
    size: usize,
    job: *mut u8,
    required: usize,
    queued: bool,
    output: bool,
) -> bool {
    // SAFETY: The request and local storage remain live until return.
    unsafe { prepare_job(input, size, job, required, queued, output) }
}

#[cfg(test)]
pub fn prepare_fixture_job(
    input: Option<&[u8]>,
    job: &mut [u8],
    queued: bool,
    output: bool,
) -> bool {
    let (bytes, size) = input.map_or((core::ptr::null(), job.len()), |input| {
        (input.as_ptr(), input.len())
    });
    // SAFETY: The distinct slices back both byte ranges, including the
    // one-byte offset input. The null input fails before the first read.
    unsafe { prepare_job(bytes, size, job.as_mut_ptr(), job.len(), queued, output) }
}

/// # Safety
/// Pass the local engine result and the exclusive scalar count. Lend one
/// separate writable scalar when available, otherwise pass null.
// SAFETY: The service checks both the output pointer and its capacity.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpu_job_reply(
    queued: bool,
    result: u32,
    value: u64,
    output: Option<&mut MaybeUninit<u64>>,
    count: &mut u32,
) -> i32 {
    submission::job_reply(
        queued,
        result,
        value,
        count,
        output.map(|slot| {
            move |word| {
                slot.write(word);
            }
        }),
    )
}

// SAFETY: The native adapter supplies zero capacity for an absent buffer.
#[unsafe(no_mangle)]
extern "C" fn pectin_gpu_can_publish(capacity: u32) -> bool {
    submission::can_publish(capacity)
}

/// # Safety
/// After can_publish succeeds, lend three writable scalar words and their
/// distinct count. Supply the local result only if acquisition succeeded.
// SAFETY: The service retains the checked IOKit storage across acquisition.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpu_buffer_reply(
    buffer: Option<&ScreenBuffer>,
    failure: i32,
    output: &mut [MaybeUninit<u64>; 3],
    count: &mut u32,
) -> i32 {
    submission::buffer_reply(buffer, failure, count, |words| {
        output[0].write(words[0]);
        output[1].write(words[1]);
        output[2].write(words[2]);
    })
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: Trap without using the stack or unwinding into the kernel.
    // The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
