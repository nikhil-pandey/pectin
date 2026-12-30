//! Transferring an acquired texture to its locked pass or compute dispatch.
//! The owner retains the cache pin or the uncached allocation, never both.

use crate::pass::Texture;
use crate::shadow::cache::Entry;
use crate::shadow::{JobView, Key};
use core::ffi::c_void;
use core::mem::offset_of;
use core::ptr;
use pectin_graphics_layout::image::{MAX_LEVELS, Miptree};
use pectin_graphics_layout::transfer::{Buffer, Surface};

#[repr(C)]
struct Compute {
    entry: *mut Entry,
    uncached: *mut Buffer,
    destination: Surface,
}

#[repr(C)]
struct Render {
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

#[repr(C)]
pub(super) struct Output {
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
    assert!(size_of::<Output>() == 40 && align_of::<Output>() == 8);
    assert!(offset_of!(Output, compute) == 0 && offset_of!(Output, render) == 8);
    assert!(offset_of!(Output, count) == 16 && offset_of!(Output, error) == 24);
    assert!(offset_of!(Output, capacity) == 32);
};

impl Output {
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
