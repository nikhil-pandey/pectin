//! Compute and render share one locked texture acquisition. Publish only
//! pinned entries. The backend retains the underlying GPU allocations.

use super::storage::{self, Cache};
use super::transfer;
use crate::pass::Texture;
use crate::pass_ffi::wrappers::Wrappers;
use crate::resources::Client;
use crate::shadow::cache::Entry;
use crate::shadow::{
    AcquireStatus, Acquisition, Allocation, CAPACITY, JobView, Key, Removals, Slot, Storage,
};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use pectin_graphics_layout::image::Miptree;
use pectin_graphics_v3d::compiler as v3d;

use pectin_graphics_layout::transfer::{
    Buffer, Surface, miptree_base, raster_surface, uif_surface,
};

type Bound = *const c_void;

pub(crate) struct Job<'a> {
    pub(crate) context: *mut c_void,
    pub(crate) ops: &'a Ops,
}

#[repr(C)]
pub(crate) struct Ops {
    wrappers: unsafe extern "C" fn(*mut c_void) -> Wrappers,
    cache: &'static storage::Ops,
    store_tree: unsafe extern "C" fn(*mut c_void, &Miptree),
    copy: unsafe extern "C" fn(*mut c_void, *const Entry, &Surface) -> transfer::Projection,
    tfu: &'static transfer::Ops,
    create_entry: unsafe extern "C" fn(*mut c_void, &Surface) -> *mut Entry,
    clock: *mut u64,
    begin: unsafe extern "C" fn(*mut c_void, &Texture, &Selection, u32),
    finish: unsafe extern "C" fn(
        *mut c_void,
        &Selection,
        Reservation,
        u32,
        &Surface,
        Option<&Surface>,
    ) -> Bound,
    views: unsafe extern "C" fn(*mut c_void, &mut super::Views) -> u32,
    existing: unsafe extern "C" fn(*mut c_void, u32) -> Bound,
}

#[repr(C)]
struct Selection {
    key: Key,
    entry: *mut Entry,
    plan: Acquisition,
}

#[repr(C)]
struct Reservation {
    entry: *mut Entry,
    status: AcquireStatus,
}

const _: () = {
    assert!(size_of::<Ops>() == 88 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, wrappers) == 0 && offset_of!(Ops, cache) == 8);
    assert!(offset_of!(Ops, store_tree) == 16 && offset_of!(Ops, copy) == 24);
    assert!(offset_of!(Ops, tfu) == 32 && offset_of!(Ops, create_entry) == 40);
    assert!(offset_of!(Ops, clock) == 48 && offset_of!(Ops, begin) == 56);
    assert!(offset_of!(Ops, finish) == 64 && offset_of!(Ops, views) == 72);
    assert!(offset_of!(Ops, existing) == 80);
    assert!(size_of::<Selection>() == 168 && align_of::<Selection>() == 8);
    assert!(offset_of!(Selection, key) == 0 && offset_of!(Selection, entry) == 152);
    assert!(offset_of!(Selection, plan) == 160);
    assert!(size_of::<Reservation>() == 16 && align_of::<Reservation>() == 8);
    assert!(offset_of!(Reservation, entry) == 0 && offset_of!(Reservation, status) == 8);
};

// Confined to one acquisition under g_lock. The selected entry survives
// every callback. Evictions only happen on a miss, before create_entry.
struct Native<'a> {
    context: *mut c_void,
    ops: &'a Ops,
    cache: Cache<'a>,
    texture: &'a Texture,
    entry: *mut Entry,
    bytes: u32,
    format: u32,
    source: Option<Surface>,
    destination: Surface,
}

impl Native<'_> {
    fn raster(&self, bo: *mut Buffer) -> Surface {
        let t = self.texture;
        raster_surface(bo, t.offset, t.width, t.height, t.pitch, self.format)
    }
}

impl Storage for Native<'_> {
    fn wrap(&mut self) -> bool {
        let t = self.texture;
        // SAFETY: Only render jobs call wrap. The compiler lock protects
        // the current pass and its shared client buffer list.
        let bo = unsafe {
            (self.ops.wrappers)(self.context).texture(
                t,
                t.source_span(),
                t.gpu_clean != 0,
                t.owned_bo != 0,
                false,
            )
        };
        if bo.is_null() {
            return false;
        }
        self.source = Some(self.raster(bo));
        true
    }

    fn slots(&self, slots: &mut [Slot; CAPACITY]) {
        self.cache.slots(slots);
    }

    fn remove(&mut self, removals: Removals) {
        self.cache.remove(removals);
    }

    fn allocate(&mut self, need: u32, tree: Option<&Miptree>) -> Option<Allocation> {
        let (bo, allocation) = self.cache.shadow(need)?;
        self.destination = match tree {
            Some(tree) => {
                // SAFETY: The locked job copies the borrowed layout into
                // its own storage before any copy or publication.
                unsafe { (self.ops.store_tree)(self.context, tree) };
                miptree_base(tree, bo, 0, self.format)
            }
            None => uif_surface(bo, 0, self.texture.width, self.texture.height, self.format),
        };
        self.bytes = allocation.bytes;
        Some(allocation)
    }

    fn fill(&mut self, mask: u32) -> bool {
        // Compute uses a synchronous, stack-local raster wrapper matching
        // wrap_bo_ex. The source is never written by this submission.
        let t = self.texture;
        let mut bo = Client::new(
            t.handle,
            t.va,
            t.source_span(),
            t.gpu_clean != 0,
            true,
            false,
        )
        .buffer();
        let source = self.raster(&raw mut bo);
        // SAFETY: Either the selected entry or our new allocation retains
        // the destination through this copy. No cache metadata borrow
        // overlaps the submission. The source wrapper lives until return.
        unsafe {
            let copy = (self.ops.copy)(self.context, self.entry, &self.destination);
            copy.run(self.ops.tfu, &source, mask)
        }
    }

    fn recycle(&mut self) {
        // SAFETY: A failed new fill leaves the destination owned by this job.
        unsafe { self.cache.give(self.destination.bo.cast()) }
    }

    fn create_entry(&mut self) {
        // SAFETY: The job owns a complete destination. Native code returns
        // null or a fresh initialized entry, unpublished until we return.
        self.entry = unsafe { (self.ops.create_entry)(self.context, &self.destination) };
    }

    fn entry(&mut self) -> Option<&mut Entry> {
        // SAFETY: The lock excludes other users of this live entry. Borrowing
        // self exclusively prevents a callback until the metadata borrow ends.
        unsafe { self.entry.as_mut() }
    }
}

impl Job<'_> {
    /// # Safety
    /// Hold the compiler lock throughout the lifetime of the returned
    /// view. This request must retain the device and its buffer pool.
    pub(crate) unsafe fn cache(&self) -> Cache<'_> {
        // SAFETY: The request lends its live, locked storage operations.
        unsafe { Cache::locked(self.ops.cache) }
    }

    /// # Safety
    /// Borrow only from a render request under the compiler lock. The
    /// wrapper list and buffer pool are live through this subdraw.
    pub(crate) unsafe fn wrappers(&self) -> Wrappers {
        // SAFETY: Render retains the pass through the matching Finish.
        unsafe { (self.ops.wrappers)(self.context) }
    }

    /// # Safety
    /// Hold the compiler lock. Lend a current pass with up to 32 live views
    /// and the exclusive scratch required by acquire. The surface remains
    /// valid only until this job ends or splits.
    pub(crate) unsafe fn render(&self, texture: &Texture, format: u32) -> Bound {
        let mut copies = [MaybeUninit::uninit(); 32];
        // SAFETY: Sample the current job after any split. The callback
        // writes exactly count complete records and retains no pointers.
        let count = unsafe { (self.ops.views)(self.context, &mut copies) };
        // SAFETY: Only the just-published prefix is examined.
        let slot = JobView::new(texture, format).lookup(unsafe { super::active(&copies, count) });
        if slot != u32::MAX || count == copies.len() as u32 {
            // SAFETY: An in-range slot selects a live surface. A miss at
            // capacity reports the original diagnostic without allocation.
            return unsafe { (self.ops.existing)(self.context, slot) };
        }
        // SAFETY: There is space to append to the still-locked pass.
        unsafe { self.acquire(texture, format, count, true) }
    }

    /// # Safety
    /// Hold the compiler lock and provide the exclusive scratch required
    /// by acquire, including one unused compute reference at slot.
    pub(crate) unsafe fn compute(&self, texture: &Texture, format: u32, slot: u32) -> Bound {
        // SAFETY: The dispatcher reserves a separate slot for each new copy.
        unsafe { self.acquire(texture, format, slot, false) }
    }

    /// # Safety
    /// The locked cache, disjoint exclusive clock and caller-owned job
    /// satisfy mfcs_shadow.h. Callbacks never unwind. Begin may lend the
    /// immutable texture and key to the job only through Finish. Its output
    /// slot is exclusive and survives all storage operations.
    unsafe fn acquire(&self, texture: &Texture, format: u32, slot: u32, render: bool) -> Bound {
        // SAFETY: The lock covers selection, any compaction and publication.
        let cache = unsafe { self.cache() };
        let key = Key::new(texture, format);
        let (entry, plan, count) = cache.select(&key, render);
        let selection = Selection { key, entry, plan };
        // SAFETY: Both inputs outlive this request. Count a miss before
        // layout or allocation, even if the reservation will fail.
        unsafe { (self.ops.begin)(self.context, texture, &selection, slot) };
        if entry.is_null() {
            v3d::record_shadow_miss();
        }
        let mut storage = Native {
            context: self.context,
            ops: self.ops,
            cache,
            texture,
            entry,
            bytes: 0,
            format,
            source: None,
            destination: Surface::default(),
        };
        // SAFETY: Only the selected or freshly allocated node can advance
        // this clock. Native callbacks leave it untouched.
        let clock = unsafe { &mut *self.ops.clock };
        let status = selection
            .plan
            .execute(&selection.key, count, clock, &mut storage);
        let entry = storage.entry;
        if matches!(status, AcquireStatus::Ready) && !entry.is_null() {
            // SAFETY: The new entry is pinned and fits the table at the
            // actual pooled buffer size returned by allocation.
            unsafe { cache.publish(entry, storage.bytes) };
        }
        if matches!(status, AcquireStatus::Reused) {
            if selection.plan.hit {
                v3d::record_shadow_hit();
            } else {
                v3d::record_shadow_miss();
            }
        }
        let result = Reservation { entry, status };
        // SAFETY: Finish consumes the result and drops both input pointers,
        // retaining only the pinned surface or the owned uncached buffer.
        unsafe {
            (self.ops.finish)(
                self.context,
                &selection,
                result,
                slot,
                &storage.destination,
                storage.source.as_ref(),
            )
        }
    }
}
