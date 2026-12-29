//! Private cache policy exports from graphics/compiler/mfcs_shadow.h.
#![allow(unsafe_code, reason = "C ABI exports for compiler-owned cache records")]

mod acquisition;
#[cfg(feature = "comparison")]
mod comparison;

use crate::resources::retirement;
use crate::shadow::cache::{self, Entry};
use crate::shadow::{
    self, BufferPool, CAPACITY, CopyState, JobView, Key, MipStore, Removals, Slot,
};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};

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

// SAFETY: Unique by-value implementation in mfcs_shadow.h. The caller
// has validated the mip layout against MFCS_MAX_LEVELS.
#[unsafe(no_mangle)]
extern "C" fn pectin_shadow_transfers(levels: u32, mask: u32, no_sync: bool) -> shadow::Transfers {
    shadow::Transfers::plan(levels, mask, no_sync)
}

#[repr(C)]
struct CopySlot {
    state: CopyState,
    needs_copy: *mut bool,
    entry: *mut Entry,
}

#[repr(C)]
pub(crate) struct CopyOps {
    slot: unsafe extern "C" fn(*mut c_void, u32) -> CopySlot,
    reader: unsafe extern "C" fn(u32, *mut u32) -> *mut c_void,
    destination: unsafe extern "C" fn(*mut c_void, u32) -> u32,
    retire_step: unsafe extern "C" fn(*mut c_void, retirement::Step, u64) -> u64,
    access: unsafe extern "C" fn(*mut c_void, u32) -> crate::resources::Access,
    fill: unsafe extern "C" fn(*mut c_void, u32, bool, u32) -> bool,
}

const _: () = {
    assert!(size_of::<CopySlot>() == 32 && align_of::<CopySlot>() == 8);
    assert!(offset_of!(CopySlot, state) == 0 && offset_of!(CopySlot, needs_copy) == 16);
    assert!(offset_of!(CopySlot, entry) == 24);
    assert!(size_of::<CopyOps>() == 48 && align_of::<CopyOps>() == 8);
    assert!(offset_of!(CopyOps, slot) == 0 && offset_of!(CopyOps, reader) == 8);
    assert!(offset_of!(CopyOps, destination) == 16 && offset_of!(CopyOps, retire_step) == 24);
    assert!(offset_of!(CopyOps, access) == 32 && offset_of!(CopyOps, fill) == 40);
};

/// # Safety
/// Hold the compiler lock and exclusively lend the copied cursor. Retain
/// the current pass, its initialized shadow prefix, diagnostics and context.
/// Each slot supplies a live writable flag and a null or pinned, initialized
/// cache entry prefix. Keep both aligned and disjoint from the cursor.
/// The callbacks obey mfcs_shadow.h. Only the pending storage wait may
/// remove older passes. No callback may access the cursor.
pub(crate) unsafe fn copy_shadows(
    copied: &mut u32,
    count: u32,
    context: *mut c_void,
    ops: &CopyOps,
    pending: crate::pass_ffi::pending::Pending<'_>,
) -> bool {
    while *copied < count {
        let index = *copied;
        // SAFETY: The slot and its flag are live in the active shadow prefix.
        let slot = unsafe { (ops.slot)(context, index) };
        // SAFETY: This read ends before any callback can access the slot.
        if unsafe { *slot.needs_copy } {
            let remaining = slot.state.execute(
                |prior| {
                    let mut views = 0;
                    // SAFETY: The locked queue retains each reader until wait.
                    let pass = unsafe { (ops.reader)(prior, &mut views) };
                    (pass, views)
                },
                // SAFETY: Only query the views returned for this live reader.
                |pass, view| unsafe { (ops.destination)(pass, view) },
                // SAFETY: Receipt acquisition and submission retain the reader.
                |pass, step, value| unsafe { (ops.retire_step)(pass, step, value) },
                // SAFETY: The source is bound and the current pass cannot retire.
                || pending.wait(unsafe { (ops.access)(context, index) }),
                // SAFETY: The pin survives a wait. End the borrow before fill.
                || unsafe { slot.entry.as_ref() }.map_or(0, Entry::dirty_levels),
                // SAFETY: Native code owns the live surfaces and receipt slots.
                |queued, mask| unsafe { (ops.fill)(context, index, queued, mask) },
            );
            let Some(remaining) = remaining else {
                return false;
            };
            // SAFETY: No callback overlaps publication under the compiler lock.
            unsafe { *slot.needs_copy = false };
            // SAFETY: The current pass retains its pin and the entry is exclusive.
            if let Some(entry) = unsafe { slot.entry.as_mut() } {
                entry.finish(true, remaining);
            }
        }
        *copied += 1;
    }
    true
}

/// # Safety
/// Hold the compiler lock and exclusively lend the initialized 64-slot table.
/// Each non-null pointer must identify a distinct, live, aligned, initialized
/// entry prefix. Lend an immutable, initialized texture or null and
/// exclusive store scratch, disjoint from the cache.
/// Do not access entries through pinned references until the call returns.
// SAFETY: Sole implementation of pectin_shadow_store_mip in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_shadow_store_mip(
    entries: &mut [Option<&mut Entry>; CAPACITY],
    count: u32,
    handle: u32,
    root: Option<&crate::pass::Texture>,
    format: u32,
    store: &mut MipStore,
) -> Removals {
    let key = root
        .map(|texture| Key::new(texture, format))
        .unwrap_or_default();
    cache::store_mip(
        &mut entries[..(count as usize).min(CAPACITY)],
        handle,
        &key,
        store,
    )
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
