//! Transferring an acquired texture to its locked pass or compute dispatch.
//! The owner retains the cache pin or the uncached allocation, never both.

use super::storage::{Cache, Hold};
use super::transfer;
use crate::pass::Texture;
use crate::pass_ffi::{Record, pending::Pending};
use crate::resources::{Access, retirement};
use crate::shadow::cache::Entry;
use crate::shadow::{CopyState, JobView, Key};
use core::ffi::{c_char, c_void};
use core::mem::offset_of;
use core::ptr;
use pectin_graphics_layout::image::{MAX_LEVELS, Miptree};
use pectin_graphics_layout::transfer::{Buffer, Surface};

#[repr(C)]
#[derive(Default)]
pub(crate) struct Compute {
    pub(crate) entry: *mut Entry,
    uncached: *mut Buffer,
    pub(crate) destination: Surface,
}

#[repr(C)]
pub(crate) struct Render {
    handle: u32,
    offset: u32,
    pitch: u32,
    width: u32,
    height: u32,
    metal: u32,
    source: Surface,
    destination: Surface,
    levels: u32,
    offsets: [u32; MAX_LEVELS],
    pitches: [u32; MAX_LEVELS],
    tree: Miptree,
    entry: *mut Entry,
    pending: bool,
    receipts: [u64; MAX_LEVELS],
}

pub(crate) struct Output {
    compute: *mut Compute,
    render: *mut Render,
    count: *mut u32,
    pub(super) error: *mut u8,
    pub(super) capacity: usize,
}

pub(super) struct Deferred<'a> {
    pub(super) source: Surface,
    pub(super) raster: &'a Key,
    pub(super) tree: &'a Miptree,
}

const _: () = {
    assert!(size_of::<Compute>() == 56 && align_of::<Compute>() == 8);
    assert!(offset_of!(Compute, entry) == 0 && offset_of!(Compute, uncached) == 8);
    assert!(offset_of!(Compute, destination) == 16);
    assert!(size_of::<Render>() == 736 && align_of::<Render>() == 8);
    assert!(offset_of!(Render, handle) == 0 && offset_of!(Render, offset) == 4);
    assert!(offset_of!(Render, pitch) == 8 && offset_of!(Render, width) == 12);
    assert!(offset_of!(Render, height) == 16 && offset_of!(Render, metal) == 20);
    assert!(offset_of!(Render, source) == 24 && offset_of!(Render, destination) == 64);
    assert!(offset_of!(Render, levels) == 104 && offset_of!(Render, offsets) == 108);
    assert!(offset_of!(Render, pitches) == 168 && offset_of!(Render, tree) == 228);
    assert!(offset_of!(Render, entry) == 600 && offset_of!(Render, pending) == 608);
    assert!(offset_of!(Render, receipts) == 616 && MAX_LEVELS == 15);
};

impl Output {
    /// # Safety
    /// Hold the compiler mutex over the recording's active shadow prefix.
    /// Retain a disjoint, writable diagnostic span through acquisition.
    pub(super) unsafe fn render(pass: *mut Record, error: *mut u8, capacity: usize) -> Self {
        // SAFETY: The stationary recording owns the slots and their count.
        unsafe {
            Self {
                compute: ptr::null_mut(),
                render: (&raw mut (*pass).shadow).cast(),
                count: &raw mut (*pass).nshadow,
                error,
                capacity,
            }
        }
    }

    pub(crate) fn compute(compute: *mut Compute, error: *mut u8, capacity: usize) -> Self {
        Self {
            compute,
            render: ptr::null_mut(),
            count: ptr::null_mut(),
            error,
            capacity,
        }
    }

    #[cfg(native_mip_cache)]
    pub(crate) fn slot(compute: &mut Compute, error: &mut [u8]) -> Self {
        Self::compute(compute, error.as_mut_ptr(), error.len())
    }

    pub(crate) fn diagnostic(&self) -> (*mut c_char, usize) {
        (self.error.cast(), self.capacity)
    }

    pub(super) fn fail(&self, message: core::fmt::Arguments<'_>) -> *const c_void {
        // SAFETY: Both request kinds retain a separate writable error span.
        unsafe { crate::pass_ffi::report(self.error, self.capacity, message) };
        ptr::null()
    }

    /// # Safety
    /// Hold the compiler lock and lend the render pass's live shadow prefix.
    pub(super) unsafe fn views(&self, views: &mut super::Views) -> u32 {
        // SAFETY: The pass owns an initialized count and at most 32 views.
        let count = unsafe { *self.count };
        for (i, out) in views[..count as usize].iter_mut().enumerate() {
            // SAFETY: This prefix is initialized and stable until a split.
            let shadow = unsafe { &*self.render.add(i) };
            out.write(JobView {
                handle: shadow.handle,
                offset: shadow.offset,
                pitch: shadow.pitch,
                width: shadow.width,
                height: shadow.height,
                format: shadow.destination.format,
                levels: shadow.levels,
            });
        }
        count
    }

    /// # Safety
    /// Slot is within the initialized, retained render prefix.
    pub(super) unsafe fn existing(&self, slot: u32) -> *const c_void {
        // SAFETY: The retained descriptor is stationary until job release.
        unsafe { (&raw const (*self.render.add(slot as usize)).destination).cast() }
    }

    /// # Safety
    /// Select a live, exclusively owned compute slot after the final use of
    /// its destination. The slot must remain live through the release.
    pub(crate) unsafe fn compute_hold(&self, slot: u32) -> Hold {
        // SAFETY: The slot holds one cache pin or one uncached buffer.
        unsafe {
            let output = self.compute.add(slot as usize);
            Hold {
                entry: &raw mut (*output).entry,
                buffer: (&raw mut (*output).uncached).cast(),
            }
        }
    }

    /// # Safety
    /// The caller reserves a distinct, writable compute slot for this copy.
    pub(super) unsafe fn reset_compute(&self, slot: u32) {
        // SAFETY: Zeroes represent an empty reference even if acquisition fails.
        unsafe { self.compute.add(slot as usize).write_bytes(0, 1) };
    }

    /// # Safety
    /// Transfer one pin or allocation to a reserved slot. Render owns the
    /// next free slot and its count. Compute already cleared this slot. No
    /// borrower accesses the output or its underlying BO during publication.
    pub(super) unsafe fn publish(
        &self,
        slot: u32,
        texture: &Texture,
        levels: u32,
        entry: *mut Entry,
        destination: Surface,
        deferred: Option<Deferred<'_>>,
    ) -> *const c_void {
        if !self.compute.is_null() {
            // SAFETY: The dispatch owns the exclusive, pre-cleared slot.
            unsafe {
                let output = self.compute.add(slot as usize);
                (*output).entry = entry;
                if entry.is_null() {
                    (*output).uncached = destination.bo;
                }
                (*output).destination = destination;
                return (&raw const (*output).destination).cast();
            }
        }
        // SAFETY: Clear every byte of a newly claimed slot, including stale
        // receipts from earlier jobs. No pointer to request scratch escapes.
        unsafe {
            let output = self.render.add(slot as usize);
            *self.count = slot + 1;
            output.write_bytes(0, 1);
            (*output).handle = texture.handle;
            (*output).offset = texture.offset;
            (*output).pitch = texture.pitch;
            (*output).width = texture.width;
            (*output).height = texture.height;
            (*output).metal = texture.pixel_format;
            (*output).levels = levels;
            (*output).destination = destination;
            (*output).entry = entry;
            if let Some(copy) = deferred {
                (*output).pending = true;
                (*output).source = copy.source;
                (*output).tree.clone_from(copy.tree);
                (*output).offsets = copy.raster.level_offset;
                (*output).pitches = copy.raster.level_pitch;
            }
            (&raw const (*output).destination).cast()
        }
    }
}

/// The pass owns these slots from publication through its last reader.
pub(crate) struct Shadows {
    slots: *mut Render,
    count: *mut u32,
    copied: *mut u32,
}

impl Shadows {
    /// # Safety
    /// Keep the recording and all published shadows stationary through
    /// each operation. The locked owner has exclusive access to both
    /// cursors until all readers have finished.
    pub(crate) unsafe fn of(pass: *mut Record) -> Self {
        // SAFETY: The pass embeds a full table and separate live cursors.
        unsafe {
            Self {
                slots: (&raw mut (*pass).shadow).cast(),
                count: &raw mut (*pass).nshadow,
                copied: &raw mut (*pass).nshadow_copied,
            }
        }
    }
}

#[cfg(native_shared_jobs)]
impl Shadows {
    /// # Safety
    /// Supply two process-lifetime BOs for a 64x64 BGRA8 raster and its UIF
    /// copy. Own the empty pass slots and clear them before pass retirement.
    pub(crate) unsafe fn shared_copy(
        &self,
        src: ptr::NonNull<Buffer>,
        dst: ptr::NonNull<Buffer>,
        pending: bool,
    ) {
        use pectin_graphics_layout::image::format::BGRA8_UNORM;
        use pectin_graphics_layout::transfer::{raster_surface, uif_surface};
        // SAFETY: Render contains integer fields, flags, null-capable raw
        // pointers and numeric surface and miptree records. Zero disables
        // the unused mip and receipt slots.
        let mut slot: Render = unsafe { core::mem::zeroed() };
        // SAFETY: Both allocations remain live. Only this pass's owner
        // writes the first slot and publishes it through the count.
        unsafe {
            slot.handle = src.as_ref().handle;
            slot.pitch = 256;
            slot.width = 64;
            slot.height = 64;
            slot.metal = 80;
            slot.levels = 1;
            slot.source = raster_surface(src.as_ptr(), 0, 64, 64, 256, BGRA8_UNORM);
            slot.destination = uif_surface(dst.as_ptr(), 0, 64, 64, BGRA8_UNORM);
            slot.pending = pending;
            self.slots.write(slot);
            self.count.write(1);
            self.copied.write(u32::from(!pending));
        }
    }

    /// # Safety
    /// Own the retained pass after copying and before queue retirement.
    pub(crate) unsafe fn clear_shared(&self) {
        // SAFETY: The BOs are borrowed, so neither pass must release them.
        unsafe {
            self.count.write(0);
            self.copied.write(0);
        }
    }
}

impl Shadows {
    /// # Safety
    /// Hold the compiler lock over the initialized shadow prefix. Each
    /// entry owns a cache pin or uncached allocation. The pass has finished
    /// using every slot and lends both disjoint cursors exclusively.
    pub(super) unsafe fn release(self, cache: Cache<'_>) {
        // SAFETY: The pass retains the active prefix through release.
        let count = unsafe { *self.count };
        for index in 0..count as usize {
            // SAFETY: Each slot transfers its single pin or buffer once.
            // No slot borrow survives cache removal or buffer recycling.
            unsafe {
                let slot = self.slots.add(index);
                let hold = Hold {
                    entry: &raw mut (*slot).entry,
                    buffer: (&raw mut (*slot).destination.bo).cast(),
                };
                cache.release(hold, false);
            }
        }
        // SAFETY: No copy or release can observe the retired prefix.
        unsafe {
            *self.copied = 0;
            *self.count = 0;
        }
    }

    /// # Safety
    /// The locked pass retains the completed prefix and exclusively lends
    /// its initialized receipt arrays through every wait and invalidation.
    pub(crate) unsafe fn finish(self, pending: Pending<'_>) -> bool {
        // SAFETY: This cursor never exceeds the active shadow prefix.
        let copied = unsafe { *self.copied };
        let mut ok = true;
        for index in 0..copied as usize {
            // SAFETY: The pass owns all receipt slots, including zeros for
            // unscheduled levels. The other fields are copied before waiting.
            let (levels, handle, receipts) = unsafe {
                let slot = self.slots.add(index);
                ((*slot).levels, (*slot).handle, &mut (*slot).receipts)
            };
            ok &= retirement::copies(
                receipts,
                levels,
                handle,
                // SAFETY: Wait only for nonzero receipts on the owning device.
                |sequence| unsafe { pending.queue().wait(sequence) },
                |handle, sid| pending.cache().invalidate(handle, sid),
            );
        }
        ok
    }

    /// # Safety
    /// Hold the compiler lock over this pass and the pending queue. Every
    /// dirty slot retains both surfaces, its optional pin and an initialized
    /// mip layout. Supply an exclusive copied cursor and disjoint diagnostic
    /// span. Only the storage wait may retire earlier readers. No callback
    /// may unwind, reenter, retain a temporary or retire this recording.
    pub(crate) unsafe fn copy(
        self,
        ticket: bool,
        pending: Pending<'_>,
        error: *mut c_char,
        capacity: usize,
    ) -> bool {
        // SAFETY: Both cursors belong to the locked recording. The active
        // prefix remains unchanged until these copies complete.
        let (copied, count) = unsafe { (&mut *self.copied, *self.count) };
        while *copied < count {
            // SAFETY: Publication initialized the slot. A clean hit has no
            // raster source, so inspect only its flag before continuing.
            let slot = unsafe { self.slots.add(*copied as usize) };
            // SAFETY: No other recording thread may change this flag.
            if !unsafe { (*slot).pending } {
                *copied += 1;
                continue;
            }
            // SAFETY: Sample the live queue for this copy, after any waits
            // performed for earlier slots. Both BOs belong to this pass.
            let (state, entry) = unsafe {
                let src = (*slot).source.bo;
                let dst = (*slot).destination.bo;
                (
                    CopyState {
                        destination: (*dst).handle,
                        pending: pending.count(),
                        levels: (*slot).levels,
                        ticket,
                        queued_compute: pending.queue().queued_compute(),
                        destination_clean: (*dst).no_sync,
                        source_clean: (*src).no_sync,
                    },
                    (*slot).entry,
                )
            };
            let remaining = state.execute(
                // SAFETY: The locked queue retains every reader until
                // the storage wait. Inspect only unpublished readers.
                |index| unsafe { pending.reader(index) },
                // SAFETY: The active prefix retains initialized destinations.
                |(_, slots), view| unsafe { (*(*slots.add(view as usize)).destination.bo).handle },
                // SAFETY: Acquisition and submission retain the live reader.
                |(pass, _), step, value| unsafe { pending.retire_step(pass, step, value) },
                || {
                    // SAFETY: Copy the source identity before retiring any
                    // conflicting job. Never borrow an earlier pass across it.
                    let access = unsafe {
                        let src = (*slot).source.bo;
                        Access {
                            handle: (*slot).handle,
                            offset: (*src).offset,
                            surface_id: (*src).surface_id,
                            shared_read: (*src).shared_read,
                        }
                    };
                    pending.wait(access);
                },
                // SAFETY: This pin survives the wait. End its borrow before fill.
                || unsafe { entry.as_ref() }.map_or(0, Entry::dirty_levels),
                |queued, mask| {
                    // SAFETY: The current recording retains the initialized
                    // slot. Only queued transfers borrow its receipt array.
                    let slot = unsafe { &mut *slot };
                    let copy = transfer::Projection {
                        destination: &slot.destination,
                        tree: &slot.tree,
                        offsets: &slot.offsets,
                        pitches: &slot.pitches,
                        error,
                        capacity,
                        width: slot.width,
                        height: slot.height,
                        format: slot.metal,
                        levels: slot.levels,
                    };
                    let receipts = queued.then_some(&mut slot.receipts);
                    // SAFETY: Both surfaces and their buffers remain pinned
                    // through synchronous command encoding and submission.
                    unsafe { copy.run(pending.queue(), &slot.source, mask, receipts) }
                },
            );
            let Some(remaining) = remaining else {
                return false;
            };
            // SAFETY: The recording exclusively owns the flag and the pin
            // keeps the entry live until after the last successful fill.
            unsafe {
                (*slot).pending = false;
                if let Some(entry) = entry.as_mut() {
                    entry.finish(true, remaining);
                }
            }
            *copied += 1;
        }
        true
    }
}
