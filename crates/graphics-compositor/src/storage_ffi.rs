//! Private storage.h exports. Upload pool ownership is disjoint from the
//! recording and queue state that can change during a wait.
#![allow(
    unsafe_code,
    reason = "Borrow native buffer wrappers and export the storage ABI"
)]

use crate::storage::{Buffer, Client, Handle, Storage, UploadPool, UploadSlot};
#[cfg(feature = "comparison")]
use crate::{
    batch::SyncHistory,
    compositor::Image,
    rings::Usage,
    storage::{self, Foreign, LargePool, Raster, Selected, Snapshot, Source, Stage, StreamBuffers},
};
use core::ffi::{c_char, c_void};
use core::ptr::NonNull;

// SAFETY: Unique by-value export matching storage.h and the mfv3d.h BO layout.
#[unsafe(no_mangle)]
extern "C" fn pectin_wrap_target(client: Client, twin: bool) -> Buffer {
    client.target(twin)
}

#[cfg(feature = "comparison")]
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

#[cfg(feature = "comparison")]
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

#[cfg(feature = "comparison")]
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

#[cfg(feature = "comparison")]
// SAFETY: Unique by-value export matching storage.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_raster_storage(format: i32, offset: u32, alpha: u32) -> Raster {
    storage::raster(format, offset, alpha)
}

#[cfg(feature = "comparison")]
/// # Safety
/// The caller exclusively lends the initialized batch table under g_lock.
/// Previously recorded native pointers remain idle throughout the call.
// SAFETY: Unique definition matching storage.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wrap_source(sources: &mut Foreign, client: Client) -> u32 {
    sources.sample(client).unwrap_or(u32::MAX)
}

#[cfg(feature = "comparison")]
/// # Safety
/// Under g_lock, lend the initialized table and a disjoint, exclusively
/// borrowed sync history after the job is successfully submitted.
// SAFETY: Unique definition matching storage.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_record_sources(sources: &Foreign, sync: &mut SyncHistory, target: u32) {
    sources.record(sync, target);
}

#[cfg(feature = "comparison")]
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

#[cfg(feature = "comparison")]
// SAFETY: Unique by-value export matching storage.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_stage_plan(image: Image, have_big: bool) -> Stage {
    storage::stage(image, have_big)
}

#[cfg(feature = "comparison")]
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

#[cfg(feature = "comparison")]
/// # Safety
/// Lend the locked, initialized pool with its native buffer identities stable.
// SAFETY: Unique definition matching storage.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_large_wait(pool: &LargePool) -> u32 {
    pool.wait_for().unwrap_or(u32::MAX)
}

#[cfg(feature = "comparison")]
/// # Safety
/// Exclusively lend the locked pool after waiting for the previous owner
/// and successfully allocating the next buffer. The slot is below NSUB.
// SAFETY: Unique definition matching storage.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bind_large(pool: &mut LargePool, slot: u32) {
    pool.bind(slot);
}

#[repr(C)]
pub(crate) struct UploadOps {
    waits: *const crate::flight_ffi::Operations,
    client: *const *mut c_void,
    create: unsafe extern "C" fn(u32, *const c_char, *const c_char, bool) -> Handle,
    destroy: unsafe extern "C" fn(NonNull<Buffer>),
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<UploadOps>() == 32 && align_of::<UploadOps>() == 8);
    assert!(offset_of!(UploadOps, waits) == 0 && offset_of!(UploadOps, client) == 8);
    assert!(offset_of!(UploadOps, create) == 16 && offset_of!(UploadOps, destroy) == 24);
};

impl UploadOps {
    /// # Safety
    /// Lend the initialized pool exclusively under g_lock with a validated plan
    /// and the current slot in 0..NSUB. Retire all readers before replacing the
    /// cache. For large buffer reuse, supply the locked flight.h operations and
    /// live backend with no outstanding queue or recording borrow. Callbacks
    /// must not access the pool, even during failure recovery.
    pub(crate) unsafe fn acquire(
        &self,
        pool: &mut UploadPool,
        plan: Storage,
        slot: UploadSlot,
    ) -> Handle {
        pool.acquire(
            plan,
            slot,
            // SAFETY: The previous owner is a valid slot. Only the upload pool
            // stays borrowed while wait failure can release shared receipts.
            |owner| unsafe { (*self.waits).wait_slot(*self.client, owner) },
            // SAFETY: The allocator consumes static names, returns a live BO
            // or null and checks the cache mapping before publication.
            |bytes, name, label, cache| unsafe {
                (self.create)(bytes, name.as_ptr(), label.as_ptr(), cache)
            },
            // SAFETY: Only an evicted cache BO owned by this pool is destroyed.
            |old| unsafe { (self.destroy)(old.cast()) },
        )
    }
}
