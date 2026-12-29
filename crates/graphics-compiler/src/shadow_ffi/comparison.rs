//! Standalone shadow policy and hosted cache fixtures.

use crate::shadow::{self, BufferPool, CAPACITY, Key, MipStore, Removals, Slot};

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

use super::storage::{Cache, Hold, Mip, Ops};

/// # Safety
/// Hold the compiler lock and retain the old backend through clear.
// SAFETY: Sole implementation of the hosted backend reset in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_cache_clear(ops: &Ops) {
    // SAFETY: The fixture supplies the same compiler tables as production.
    unsafe { Cache::locked(ops) }.clear();
}

/// # Safety
/// Hold the compiler lock and transfer one compute reference.
// SAFETY: Sole hosted compute release entry in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_cache_release(ops: &Ops, hold: Hold) {
    // SAFETY: The fixture holds a live slot through release.
    unsafe { Cache::locked(ops).release(hold, true) };
}

/// # Safety
/// Hold the compiler lock and lend the live mip root, if present.
// SAFETY: Sole hosted mip store entry in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_cache_store(ops: &Ops, mip: Mip) {
    // SAFETY: The fixture retains its root and exclusive cache table.
    unsafe { Cache::locked(ops).store_mip(mip) };
}
