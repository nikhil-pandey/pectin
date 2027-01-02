//! Private storage.h exports. Upload pool ownership is disjoint from the
//! recording and queue state that can change during a wait.
#![allow(
    unsafe_code,
    reason = "Borrow native buffer wrappers and export the storage ABI"
)]

#[cfg(not(feature = "comparison"))]
use crate::storage::StreamBuffers;
use crate::storage::{Buffer, Handle, Storage, UploadPool, UploadSlot};
#[cfg(feature = "comparison")]
use crate::{
    compositor::Image,
    rings::Usage,
    storage::{self, Client, Raster, Selected, Stage, StreamBuffers},
};
#[cfg(not(feature = "comparison"))]
use crate::{runtime::report::Report, runtime_ffi::log};
use core::ffi::CStr;
#[cfg(feature = "comparison")]
use core::ffi::c_char;
use core::ptr::NonNull;

// Native sub_slot owns its pool and mapped buffers through GPU completion.
// The first member has the exact layout of V3D's private mf_job_pool.
#[cfg(not(feature = "comparison"))]
#[repr(C)]
pub(crate) struct SubmissionSlot {
    pub(crate) pool: crate::v3d::PoolStorage,
    pub(crate) blur: Option<NonNull<Buffer>>,
    pub(crate) vertex: Handle,
    pub(crate) params: Handle,
}

#[cfg(not(feature = "comparison"))]
const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<SubmissionSlot>() == 80 && align_of::<SubmissionSlot>() == 8);
    assert!(offset_of!(SubmissionSlot, pool) == 0 && offset_of!(SubmissionSlot, blur) == 56);
    assert!(offset_of!(SubmissionSlot, vertex) == 64 && offset_of!(SubmissionSlot, params) == 72);
};

/// Stable native addresses. The active slot may change across a wait,
/// replay or submission. Each consumer selects it again at the point of use.
#[cfg(not(feature = "comparison"))]
#[repr(C)]
pub(crate) struct StreamStorage {
    current: *const i32,
    slots: *mut SubmissionSlot,
    compact: *mut Handle,
}

#[cfg(not(feature = "comparison"))]
const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<StreamStorage>() == 24 && align_of::<StreamStorage>() == 8);
    assert!(offset_of!(StreamStorage, current) == 0 && offset_of!(StreamStorage, slots) == 8);
    assert!(offset_of!(StreamStorage, compact) == 16);
};

#[cfg(not(feature = "comparison"))]
impl StreamStorage {
    /// # Safety
    /// Supply a live slot index under g_lock. The submission slots and
    /// compact bank each have SLOTS elements. This does not read the queue.
    pub(crate) unsafe fn at(&self, index: i32) -> (*mut SubmissionSlot, *mut Handle) {
        // SAFETY: Both arrays share the same checked index range.
        unsafe {
            (
                self.slots.add(index as usize),
                self.compact.add(index as usize),
            )
        }
    }

    /// # Safety
    /// Hold g_lock with initialized slot indices and no live queue borrow.
    pub(crate) unsafe fn current(&self) -> *mut SubmissionSlot {
        // SAFETY: The locked active index belongs to this slot array.
        unsafe { self.at(*self.current).0 }
    }

    /// # Safety
    /// Hold g_lock and supply a live, initialized recording slot. Release
    /// queue and upload-pool borrows before reading its three handles.
    pub(crate) unsafe fn buffers(&self) -> StreamBuffers {
        // SAFETY: Copy only the handles. No queue or slot borrow escapes.
        unsafe {
            let (slot, compact) = self.at(*self.current);
            StreamBuffers {
                compact: *compact,
                vertex: (*slot).vertex,
                params: (*slot).params,
            }
        }
    }
}

#[cfg(not(feature = "comparison"))]
/// # Safety
/// Supply an admitted mapped stream or packed upload with a validated
/// offset. The caller keeps the BO and mapping live through its last
/// access and ensures any writes are exclusive and in the reserved range.
pub(crate) unsafe fn mapped(buffer: Handle, offset: u32) -> *mut u8 {
    let bo = buffer.expect("admitted buffer").cast::<Buffer>();
    // SAFETY: Read only the map pointer. The BO may retain uninitialized
    // fields, and a compact BO can back two disjoint ranges of one draw.
    let base = unsafe { (*bo.as_ptr()).map }.expect("mapped draw storage");
    // SAFETY: Admission covers this offset within the live mapping.
    unsafe { base.cast::<u8>().as_ptr().add(offset as usize) }
}

#[cfg(feature = "comparison")]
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
// SAFETY: Unique by-value export matching storage.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_stage_plan(image: Image, have_big: bool) -> Stage {
    storage::stage(image, have_big)
}

#[repr(C)]
pub(crate) struct UploadOps {
    #[cfg(not(feature = "comparison"))]
    pub(crate) device: *mut core::ffi::c_void,
    #[cfg(feature = "comparison")]
    create: unsafe extern "C" fn(u32, *const c_char, *const c_char, bool) -> Handle,
    #[cfg(feature = "comparison")]
    destroy: unsafe extern "C" fn(NonNull<Buffer>),
}

const _: () = {
    use core::mem::offset_of;
    assert!(align_of::<UploadOps>() == 8);
    #[cfg(feature = "comparison")]
    assert!(size_of::<UploadOps>() == 16);
    #[cfg(feature = "comparison")]
    assert!(offset_of!(UploadOps, create) == 0 && offset_of!(UploadOps, destroy) == 8);
    #[cfg(not(feature = "comparison"))]
    assert!(offset_of!(UploadOps, device) == 0 && size_of::<UploadOps>() == 8);
};

impl UploadOps {
    /// # Safety
    /// Keep the locked device live and retain the new upload BO through
    /// retirement. The diagnostic callback may not reenter this pool.
    unsafe fn allocate(&self, bytes: u32, name: &CStr, label: &CStr, cache: bool) -> Handle {
        #[cfg(feature = "comparison")]
        // SAFETY: The script borrows the static names during allocation.
        unsafe {
            (self.create)(bytes, name.as_ptr(), label.as_ptr(), cache)
        }
        #[cfg(not(feature = "comparison"))]
        {
            let failed = || {
                let label = label.to_str().expect("internal ASCII upload label");
                // SAFETY: The mutex protects the current log during allocation.
                unsafe {
                    log(Report::new(format_args!(
                        "mfws: {label} BO ({bytes} bytes) alloc failed"
                    )))
                };
            };
            // SAFETY: This device owns the allocation until release.
            let raw = unsafe { crate::v3d::create_buffer(self.device, bytes, name, true) };
            let Some(bo) = NonNull::new(raw.cast::<Buffer>()) else {
                failed();
                return None;
            };
            if cache {
                // SAFETY: The new allocation is private. Cached copies perform
                // explicit IOKit synchronization and require a mapping.
                unsafe {
                    if (*bo.as_ptr()).map.is_none() {
                        failed();
                        self.release(bo);
                        return None;
                    }
                    (*bo.as_ptr()).no_sync = true;
                    log(Report::new(format_args!(
                        "mfws: big cache BO allocated ({} MiB)",
                        bytes >> 20
                    )));
                }
            }
            Some(bo.cast())
        }
    }

    /// # Safety
    /// Return an idle, exclusively owned BO to the matching allocator.
    unsafe fn release(&self, old: NonNull<Buffer>) {
        #[cfg(feature = "comparison")]
        // SAFETY: This script owns the previous cache allocation.
        unsafe {
            (self.destroy)(old)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: No reader can access a retired cache BO.
        unsafe {
            crate::v3d::destroy_buffer(self.device, old.as_ptr().cast())
        }
    }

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
        wait: impl FnOnce(i32),
    ) -> Handle {
        pool.acquire(
            plan,
            slot,
            wait,
            // SAFETY: The allocator consumes static names, returns a live BO
            // or null and checks the cache mapping before publication.
            |bytes, name, label, cache| unsafe { self.allocate(bytes, name, label, cache) },
            // SAFETY: Only an evicted cache BO owned by this pool is destroyed.
            |old| unsafe { self.release(old.cast()) },
        )
    }
}
