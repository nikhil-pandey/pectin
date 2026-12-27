//! Private cache policy exports from graphics/compiler/mfcs_shadow.h.
#![allow(unsafe_code, reason = "C ABI exports for compiler-owned cache records")]

use crate::shadow::JobView;
use crate::shadow::cache::{self, Entry};
use crate::shadow::{self, BufferPool, CAPACITY, Key, MipStore, Removals, Slot};
use core::mem::MaybeUninit;

type Views = [MaybeUninit<JobView>; 32];

/// # Safety
/// Only the first count entries may be read and must be initialized.
unsafe fn active(views: &Views, count: u32) -> &[JobView] {
    let prefix = &views[..count as usize];
    // SAFETY: The caller initialized the entire checked prefix.
    unsafe { prefix.assume_init_ref() }
}

/// # Safety
/// Lend an aligned, immutable array with count initialized records, count <= 32.
// SAFETY: Sole implementation of pectin_job_lookup in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_job_lookup(copies: &Views, count: u32, view: JobView) -> u32 {
    // SAFETY: The compiler lends precisely this active prefix under its lock.
    view.lookup(unsafe { active(copies, count) })
}

/// # Safety
/// Lend aligned immutable tables with count and used initialized records respectively, both <= 32.
// SAFETY: Sole implementation of pectin_job_budget in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_job_budget(
    copies: &Views,
    count: u32,
    units: &Views,
    used: u32,
) -> u32 {
    // SAFETY: Both initialized prefixes stay live throughout the lookup.
    unsafe { JobView::budget(active(copies, count), active(units, used)) }
}

/// # Safety
/// The caller supplies a live, aligned, initialized pool, immutable for the call.
// SAFETY: Unique implementation of pectin_bo_take in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bo_take(pool: &BufferPool, bytes: u32, mapped: bool) -> u32 {
    pool.take(bytes, mapped).unwrap_or(u32::MAX)
}

/// # Safety
/// The caller supplies a live, aligned, initialized pool, immutable for the call.
// SAFETY: Unique implementation of pectin_bo_give in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bo_give(pool: &BufferPool, bytes: u32) -> u32 {
    pool.give(bytes).unwrap_or(u32::MAX)
}

/// # Safety
/// Lend one aligned, initialized, immutable bound texture for the call.
/// Only the descriptor is read. No GPU memory is accessed.
// SAFETY: Unique implementation of pectin_shadow_key in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_shadow_key(texture: &crate::pass::Texture, format: u32) -> Key {
    Key::new(texture, format)
}

// SAFETY: Unique value-only implementation of pectin_shadow_acquire in mfcs_shadow.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_shadow_acquire(levels: u32, dirty: u32, render: bool) -> shadow::Acquisition {
    shadow::Acquisition::plan(levels, dirty, render)
}

/// # Safety
/// Hold the compiler lock. Lend the immutable plan from pectin_shadow_select
/// and a live matching context for the call. The synchronous, non-unwinding
/// callback must implement the operations in mfcs_shadow.h and retain the
/// selected entry, if any, until acquisition returns.
// SAFETY: Sole implementation of pectin_shadow_execute in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_shadow_execute(
    plan: &shadow::Acquisition,
    context: *mut core::ffi::c_void,
    perform: unsafe extern "C" fn(*mut core::ffi::c_void, shadow::AcquireStep) -> bool,
) -> bool {
    plan.execute(|step| {
        // SAFETY: Only the plan is borrowed across callbacks. The locked
        // native context owns the resources used by each ordered step.
        unsafe { perform(context, step) }
    })
}

// SAFETY: Unique value-only implementation of pectin_shadow_dirty in mfcs_shadow.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_shadow_dirty(dirty: u32, levels: u32) -> u32 {
    shadow::dirty_for_view(dirty, levels)
}

/// # Safety
/// Both keys must be live, aligned, initialized and immutable for the call.
// SAFETY: Unique implementation of pectin_shadow_lookup in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_shadow_lookup(cached: &Key, view: &Key, dirty: u32, pins: u32) -> u32 {
    cached.lookup(view, dirty, pins).unwrap_or(u32::MAX)
}

/// # Safety
/// All records must be live, aligned, initialized and immutable for the call.
// SAFETY: Unique implementation of pectin_shadow_store in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_shadow_store(cached: &Key, root: &Key, store: &MipStore) -> u32 {
    cached.changed_levels(root, store)
}

// SAFETY: Unique value-only implementation of pectin_shadow_cacheable in mfcs_shadow.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_shadow_cacheable(generation: u64, need: u32) -> bool {
    shadow::cacheable(generation, need)
}

// SAFETY: Unique value-only implementation of pectin_shadow_fits in mfcs_shadow.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_shadow_fits(count: u32, used: u64, bytes: u32) -> bool {
    shadow::fits(count, used, bytes)
}

/// # Safety
/// The caller supplies an exclusive, aligned array of 64 initialized scratch
/// slots for the duration of the call, disjoint from the returned plan.
// SAFETY: Unique implementation of pectin_shadow_invalidate in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_shadow_invalidate(
    slots: &mut [Slot; CAPACITY],
    count: u32,
    handle: u32,
    surface_id: u32,
) -> Removals {
    shadow::invalidate(
        &mut slots[..(count as usize).min(CAPACITY)],
        handle,
        surface_id,
    )
}

/// # Safety
/// The caller supplies an exclusive, aligned array of 64 initialized scratch
/// slots for the duration of the call, disjoint from the returned plan.
// SAFETY: Unique implementation of pectin_shadow_evict in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_shadow_evict(
    slots: &mut [Slot; CAPACITY],
    count: u32,
    need: u32,
    handle: u32,
    offset: u32,
) -> Removals {
    shadow::evict(
        &mut slots[..(count as usize).min(CAPACITY)],
        need,
        handle,
        offset,
    )
}

// SAFETY: Unique by-value implementation in mfcs_shadow.h. The caller
// has validated the mip layout against MFCS_MAX_LEVELS.
#[unsafe(no_mangle)]
extern "C" fn pectin_shadow_transfers(levels: u32, mask: u32, no_sync: bool) -> shadow::Transfers {
    shadow::Transfers::plan(levels, mask, no_sync)
}

// SAFETY: Unique scalar export returning the two flags in mfcs_shadow.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_shadow_mode(
    queue: bool,
    destination_clean: bool,
    source_clean: bool,
) -> shadow::CopyMode {
    shadow::CopyMode::new(queue, destination_clean, source_clean)
}

/// # Safety
/// Hold the compiler lock and retain the pass, its pinned copies, the
/// diagnostic buffer and the callback context for the call. Supply the
/// copied prefix and active length of the pass's initialized shadow array.
/// Each synchronous, non-unwinding callback must obey mfcs_shadow.h. Only
/// a storage wait may remove passes from the pending queue.
// SAFETY: Sole implementation of pectin_copy_shadows in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_copy_shadows(
    first: u32,
    count: u32,
    context: *mut core::ffi::c_void,
    perform: unsafe extern "C" fn(*mut core::ffi::c_void, shadow::CopyStep, u32, u32) -> u32,
) -> bool {
    shadow::copy_shadows(first, count, |step, index, value| {
        // SAFETY: The current slot advances only within the live prefix.
        // Reader indices use the locked counts and never survive a wait.
        unsafe { perform(context, step, index, value) }
    })
}

/// # Safety
/// Hold the compiler lock and lend a fully initialized array of 64 pointers
/// to live, aligned entry prefixes or null. The array, entries and view are
/// immutable and disjoint from the initialized, exclusive slot for this call.
// SAFETY: Sole implementation of pectin_shadow_select in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_shadow_select(
    entries: &[Option<&Entry>; CAPACITY],
    count: u32,
    view: &Key,
    render: bool,
    slot: &mut u32,
) -> shadow::Acquisition {
    let (index, plan) = cache::select(&entries[..(count as usize).min(CAPACITY)], view, render);
    *slot = index;
    plan
}

/// # Safety
/// Hold the compiler lock and exclusively lend the initialized 64-slot table.
/// Each non-null pointer must identify a distinct, live, aligned, initialized
/// entry prefix. Lend a disjoint immutable key and exclusive store scratch.
/// Do not access entries through pinned references until the call returns.
// SAFETY: Sole implementation of pectin_shadow_store_mip in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_shadow_store_mip(
    entries: &mut [Option<&mut Entry>; CAPACITY],
    count: u32,
    handle: u32,
    root: &Key,
    store: &mut MipStore,
) -> Removals {
    cache::store_mip(
        &mut entries[..(count as usize).min(CAPACITY)],
        handle,
        root,
        store,
    )
}

/// # Safety
/// Exclusively lend a live, initialized entry prefix and the LRU clock
/// under the compiler lock. The successful acquisition plan is disjoint.
// SAFETY: Sole implementation of pectin_shadow_pin in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_shadow_pin(
    entry: &mut Entry,
    clock: &mut u64,
    plan: &shadow::Acquisition,
) {
    entry.pin(clock, plan);
}

/// # Safety
/// Exclusively lend a live, initialized entry prefix under the compiler lock.
// SAFETY: Sole implementation of pectin_shadow_finish in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_shadow_finish(entry: &mut Entry, success: bool, remaining: u32) {
    entry.finish(success, remaining);
}

/// # Safety
/// Exclusively lend a live, initialized entry prefix under the compiler lock.
/// Keep the allocation alive for any outstanding pins.
// SAFETY: Sole implementation of pectin_shadow_detach in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_shadow_detach(entry: &mut Entry) -> bool {
    entry.detach()
}

/// # Safety
/// Exclusively lend a live, initialized entry prefix under the compiler lock.
/// Release one pin and complete the returned action before unlocking.
// SAFETY: Sole implementation of pectin_shadow_unpin in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_shadow_unpin(entry: &mut Entry) -> cache::Release {
    entry.unpin()
}
