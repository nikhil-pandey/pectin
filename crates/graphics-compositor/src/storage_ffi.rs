//! Private storage.h exports. Upload pool ownership is disjoint from the
//! recording and queue state that can change during a native wait.
#![allow(
    unsafe_code,
    reason = "Borrow native buffer wrappers and export the storage ABI"
)]

use crate::batch::SyncHistory;
use crate::compositor::Image;
use crate::rings::Usage;
use crate::storage::{
    self, Buffer, Client, Foreign, Handle, LargePool, Raster, Selected, Snapshot, Source, Stage,
    Storage, StreamBuffers, UploadPool, UploadSlot,
};

use core::ffi::c_char;
use core::ptr::NonNull;

// SAFETY: Unique by-value export matching storage.h and the mfv3d.h BO layout.
#[unsafe(no_mangle)]
extern "C" fn pectin_wrap_target(client: Client, twin: bool) -> Buffer {
    client.target(twin)
}

// SAFETY: Unique by-value export matching storage.h. No BO is dereferenced.
#[unsafe(no_mangle)]
extern "C" fn pectin_select_streams(
    streams: StreamBuffers,
    used: Usage,
    vertices: u32,
    params: u32,
) -> Selected {
    streams.select(used, vertices, params)
}

/// # Safety
/// The caller supplies the initialized prefix of the job's BO list under
/// g_lock. The list may be null for an empty job. No BO is dereferenced.
// SAFETY: Unique definition matching storage.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_draw_fits(
    bos: *const Handle,
    count: u32,
    used: Usage,
    vertices: u32,
    params: u32,
    streams: StreamBuffers,
) -> bool {
    let job = if count == 0 {
        &[]
    } else {
        // SAFETY: The locked job contains count initialized buffer pointers.
        unsafe { core::slice::from_raw_parts(bos, count as usize) }
    };
    streams.fits(job, used, vertices, params)
}

/// # Safety
/// Lend the NSUB initialized cache-reader flags immutably under g_lock.
// SAFETY: Unique definition matching storage.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_drain_cache(
    miss: bool,
    active: bool,
    readers: &crate::schedule::Pending,
) -> bool {
    storage::drain_cache(miss, active, readers)
}

// SAFETY: Unique by-value export matching storage.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_raster_storage(format: i32, offset: u32, alpha: u32) -> Raster {
    storage::raster(format, offset, alpha)
}

/// # Safety
/// The caller exclusively lends the initialized batch table under g_lock.
/// Previously recorded native pointers remain idle throughout the call.
// SAFETY: Unique definition matching storage.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wrap_source(sources: &mut Foreign, client: Client) -> u32 {
    sources.sample(client).unwrap_or(u32::MAX)
}

/// # Safety
/// Under g_lock, lend the initialized table and a disjoint, exclusively
/// borrowed sync history after the job is successfully submitted.
// SAFETY: Unique definition matching storage.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_record_sources(sources: &Foreign, sync: &mut SyncHistory, target: u32) {
    sources.record(sync, target);
}

/// # Safety
/// Supply count initialized, immutable snapshots and a live lookup key
/// under g_lock. An empty table needs no backing storage.
// SAFETY: Unique definition matching storage.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_find_upload(
    entries: *const Snapshot,
    count: u32,
    source: &Source,
) -> u32 {
    if count == 0 {
        return u32::MAX;
    }
    // SAFETY: The caller supplies either the single large-cache entry or
    // the occupied prefix of the current batch's snapshot table.
    let entries = unsafe { core::slice::from_raw_parts(entries, count as usize) };
    storage::find(entries, source).map_or(u32::MAX, |i| i as u32)
}

// SAFETY: Unique by-value export matching storage.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_stage_plan(image: Image, have_big: bool) -> Stage {
    storage::stage(image, have_big)
}

// SAFETY: Unique by-value export matching storage.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_stage_storage(
    stage: Stage,
    usage: Usage,
    pack_small: bool,
    capacity: u32,
) -> Storage {
    stage.place(usage, pack_small, capacity)
}

/// # Safety
/// Lend the locked, initialized pool with its native buffer identities stable.
// SAFETY: Unique definition matching storage.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_large_wait(pool: &LargePool) -> u32 {
    pool.wait_for().unwrap_or(u32::MAX)
}

/// # Safety
/// Exclusively lend the locked pool after waiting for the previous owner
/// and successfully allocating the next buffer. The slot is below NSUB.
// SAFETY: Unique definition matching storage.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bind_large(pool: &mut LargePool, slot: u32) {
    pool.bind(slot);
}

#[repr(C)]
struct UploadOps {
    wait: unsafe extern "C" fn(i32),
    create: unsafe extern "C" fn(u32, *const c_char, *const c_char, bool) -> Handle,
    destroy: unsafe extern "C" fn(NonNull<Buffer>),
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<UploadOps>() == 24 && align_of::<UploadOps>() == 8);
    assert!(offset_of!(UploadOps, wait) == 0 && offset_of!(UploadOps, create) == 8);
    assert!(offset_of!(UploadOps, destroy) == 16);
};

/// # Safety
/// Lend the initialized pool exclusively under g_lock. Supply a validated
/// storage plan, the current slot in 0..NSUB and its compact buffer. The
/// callbacks obey storage.h and cannot access the pool, even on failure.
/// The cache may be replaced only after all readers have retired.
// SAFETY: Unique storage.h definition. Native handles keep their original addresses.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_allocate_upload(
    pool: &mut UploadPool,
    ops: &UploadOps,
    plan: Storage,
    index: u32,
    using_large: bool,
    compact: Handle,
) -> Handle {
    pool.acquire(
        plan,
        UploadSlot {
            index,
            using_large,
            compact,
        },
        // SAFETY: The pool only stores valid owner slots. No queue or
        // recording borrow survives this synchronous wait.
        |owner| unsafe { (ops.wait)(owner) },
        // SAFETY: Names are static C strings. The allocator returns a live
        // native BO or null and checks the cache mapping before publication.
        |bytes, name, label, cache| unsafe {
            (ops.create)(bytes, name.as_ptr(), label.as_ptr(), cache)
        },
        // SAFETY: Only an evicted cache BO owned by this pool is destroyed.
        |old| unsafe { (ops.destroy)(old.cast()) },
    )
}
