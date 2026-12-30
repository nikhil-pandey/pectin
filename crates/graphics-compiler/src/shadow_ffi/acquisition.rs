//! Compute and render share one locked texture acquisition. Publish only
//! pinned entries. The backend retains the underlying GPU allocations.

use super::binding::{Deferred, Output};
use super::storage::{self, Cache};
use super::transfer;
use crate::pass::Texture;
use crate::pass_ffi::wrappers::Wrappers;
use crate::resources::Client;
use crate::shadow::cache::Entry;
use crate::shadow::{AcquireStatus, Allocation, CAPACITY, JobView, Key, Removals, Slot, Storage};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr;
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
    queue: &'static pectin_graphics_v3d::compiler::RenderQueue,
    calloc: unsafe extern "C" fn(usize, usize) -> *mut c_void,
    clock: *mut u64,
    output: unsafe extern "C" fn(*mut c_void) -> Output,
}

const _: () = {
    assert!(size_of::<Ops>() == 48 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, wrappers) == 0 && offset_of!(Ops, cache) == 8);
    assert!(offset_of!(Ops, queue) == 16 && offset_of!(Ops, calloc) == 24);
    assert!(offset_of!(Ops, clock) == 32 && offset_of!(Ops, output) == 40);
};

// Confined to one acquisition under g_lock. The selected entry survives
// every callback. Evictions only happen on a miss, before create_entry.
struct Native<'a> {
    context: *mut c_void,
    ops: &'a Ops,
    cache: Cache<'a>,
    texture: &'a Texture,
    key: &'a Key,
    tree: Miptree,
    output: &'a Output,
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
                self.tree.clone_from(tree);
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
        // SAFETY: The selected entry is retained by this locked request.
        // No metadata reference spans submission or cache mutation.
        let (destination, tree, raster) = match unsafe { self.entry.as_ref() } {
            Some(entry) => (&entry.destination, &entry.tree, &entry.key),
            None => (&self.destination, &self.tree, self.key),
        };
        let copy = transfer::Projection {
            destination,
            tree,
            offsets: raster.level_offset.as_ptr(),
            pitches: raster.level_pitch.as_ptr(),
            receipts: ptr::null_mut(),
            error: self.output.error.cast(),
            capacity: self.output.capacity,
            width: t.width,
            height: t.height,
            format: t.pixel_format,
            levels: self.key.levels,
        };
        // SAFETY: Both surface wrappers and their BOs stay live through
        // the synchronous transfer. The error output is disjoint.
        unsafe { copy.run(self.ops.queue, &source, mask) }
    }

    fn recycle(&mut self) {
        // SAFETY: A failed new fill leaves the destination owned by this job.
        unsafe { self.cache.give(self.destination.bo.cast()) }
    }

    fn create_entry(&mut self) {
        // SAFETY: The C allocator returns aligned storage for this exact
        // record or null. Failure leaves ownership with the uncached job.
        self.entry = unsafe { (self.ops.calloc)(1, size_of::<Entry>()).cast() };
        if !self.entry.is_null() {
            let entry = Entry::new(
                *self.key,
                self.texture.surface_id,
                &self.tree,
                self.destination,
            );
            // SAFETY: No pointer to this exclusive allocation has escaped.
            unsafe { self.entry.write(entry) };
        }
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
    /// Hold the compiler lock and supply a render request whose active
    /// shadow prefix remains valid until the view snapshot is complete.
    pub(crate) unsafe fn views(&self, copies: &mut super::Views) -> u32 {
        // SAFETY: The output projection borrows the current pass only.
        unsafe { (self.ops.output)(self.context).views(copies) }
    }

    /// # Safety
    /// Hold the compiler lock. Lend a current pass with up to 32 live views
    /// and the exclusive scratch required by acquire. The surface remains
    /// valid only until this job ends or splits.
    pub(crate) unsafe fn render(&self, texture: &Texture, format: u32) -> Bound {
        let mut copies = [MaybeUninit::uninit(); 32];
        // SAFETY: Sample the current job after any split. Only the
        // initialized, locked shadow prefix is copied.
        let output = unsafe { (self.ops.output)(self.context) };
        // SAFETY: The locked pass retains all views through lookup.
        let count = unsafe { output.views(&mut copies) };
        // SAFETY: Only the just-published prefix is examined.
        let slot = JobView::new(texture, format).lookup(unsafe { super::active(&copies, count) });
        if slot != u32::MAX {
            // SAFETY: Lookup matched one of the current job's live surfaces.
            return unsafe { output.existing(slot) };
        }
        if count == copies.len() as u32 {
            return output.fail(format_args!(
                "more than {} sampled textures in one render pass",
                copies.len()
            ));
        }
        // SAFETY: There is space to append to the still-locked pass.
        unsafe { self.acquire(texture, format, count, true, &output) }
    }

    /// # Safety
    /// Hold the compiler lock and provide the exclusive scratch required
    /// by acquire, including one unused compute reference at slot.
    pub(crate) unsafe fn compute(&self, texture: &Texture, format: u32, slot: u32) -> Bound {
        // SAFETY: The dispatcher reserves a separate slot for each new copy.
        let output = unsafe { (self.ops.output)(self.context) };
        // SAFETY: This slot is disjoint from all earlier compute references.
        unsafe { self.acquire(texture, format, slot, false, &output) }
    }

    /// # Safety
    /// The locked cache, disjoint exclusive clock and caller-owned job
    /// satisfy mfcs_shadow.h. The output slot is exclusive and remains
    /// live through the last GPU use of its acquired destination.
    unsafe fn acquire(
        &self,
        texture: &Texture,
        format: u32,
        slot: u32,
        render: bool,
        output: &Output,
    ) -> Bound {
        // SAFETY: The lock covers selection, any compaction and publication.
        let cache = unsafe { self.cache() };
        let key = Key::new(texture, format);
        let (entry, plan, count) = cache.select(&key, render);
        if !render {
            // SAFETY: A failing acquisition must leave an empty reference.
            unsafe { output.reset_compute(slot) };
        }
        // Count a miss even if layout or allocation will fail.
        if entry.is_null() {
            v3d::record_shadow_miss();
        }
        let mut storage = Native {
            context: self.context,
            ops: self.ops,
            cache,
            texture,
            key: &key,
            tree: Miptree::default(),
            output,
            entry,
            bytes: 0,
            format,
            source: None,
            destination: Surface::default(),
        };
        // SAFETY: Only the selected or freshly allocated node can advance
        // this clock. Native callbacks leave it untouched.
        let clock = unsafe { &mut *self.ops.clock };
        let status = plan.execute(&key, count, clock, &mut storage);
        let entry = storage.entry;
        if matches!(status, AcquireStatus::Ready) && !entry.is_null() {
            // SAFETY: The new entry is pinned and fits the table at the
            // actual pooled buffer size returned by allocation.
            unsafe { cache.publish(entry, storage.bytes) };
        }
        if matches!(status, AcquireStatus::Reused) {
            if plan.hit {
                v3d::record_shadow_hit();
            } else {
                v3d::record_shadow_miss();
            }
        }
        // SAFETY: A successful selection retained or published this pin.
        // A failed fill still leaves the original entry in the table.
        let cached = unsafe { entry.as_ref() };
        let destination = match status {
            AcquireStatus::Ready => storage.destination,
            AcquireStatus::Reused => {
                let mut destination = cached.expect("reused cache pin").destination;
                destination.levels = key.levels;
                destination
            }
            AcquireStatus::LayoutError => {
                return output.fail(format_args!(
                    "{}x{} texture with {} mip levels",
                    texture.width, texture.height, key.levels,
                ));
            }
            AcquireStatus::BindError => {
                return output.fail(format_args!("could not bind raster mip chain"));
            }
            AcquireStatus::MemoryError => {
                return output.fail(format_args!(
                    "out of GPU memory for a {}x{} texture copy",
                    texture.width, texture.height,
                ));
            }
            // The transfer already supplied the diagnostic.
            AcquireStatus::FillError => return ptr::null(),
        };
        let deferred = plan.deferred.then(|| {
            let (raster, tree) = cached.map_or((&key, &storage.tree), |e| (&e.key, &e.tree));
            Deferred {
                source: storage.source.expect("deferred raster wrapper"),
                raster,
                tree,
            }
        });
        // SAFETY: Only a successful reservation reaches publication. The
        // retained destination takes ownership before any temporary expires.
        unsafe { output.publish(slot, texture, key.levels, entry, destination, deferred) }
    }
}
