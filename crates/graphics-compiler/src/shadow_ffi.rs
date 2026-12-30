//! Private cache policy exports from graphics/compiler/mfcs_shadow.h.
#![allow(unsafe_code, reason = "C ABI exports for compiler-owned cache records")]

pub(crate) mod acquisition;
mod binding;
#[cfg(feature = "comparison")]
mod comparison;
pub(crate) mod storage;
mod transfer;

use crate::shadow::cache::Entry;
use crate::shadow::{CopyState, JobView};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use pectin_graphics_layout::transfer::Surface;

pub(crate) type Views = [MaybeUninit<JobView>; 32];

/// # Safety
/// Only the first count entries may be read and must be initialized.
pub(crate) unsafe fn active(views: &Views, count: u32) -> &[JobView] {
    let prefix = &views[..count as usize];
    // SAFETY: The caller initialized the entire checked prefix.
    unsafe { prefix.assume_init_ref() }
}

#[repr(C)]
struct CopySlot {
    state: CopyState,
    needs_copy: *mut bool,
    entry: *mut Entry,
}

#[repr(C)]
struct Reader {
    pass: *mut c_void,
    receipt: u64,
    views: *const u32,
}

#[repr(C)]
pub(crate) struct CopyOps {
    slot: unsafe extern "C" fn(*mut c_void, u32) -> CopySlot,
    reader: unsafe extern "C" fn(u32) -> Reader,
    destination: unsafe extern "C" fn(*mut c_void, u32) -> u32,
    access: unsafe extern "C" fn(*mut c_void, u32) -> crate::resources::Access,
    copy: unsafe extern "C" fn(*mut c_void, u32, bool, &mut Surface) -> transfer::Projection,
    queue: &'static pectin_graphics_v3d::compiler::RenderQueue,
}

const _: () = {
    assert!(size_of::<CopySlot>() == 32 && align_of::<CopySlot>() == 8);
    assert!(offset_of!(CopySlot, state) == 0 && offset_of!(CopySlot, needs_copy) == 16);
    assert!(offset_of!(CopySlot, entry) == 24);
    assert!(size_of::<Reader>() == 24 && align_of::<Reader>() == 8);
    assert!(offset_of!(Reader, pass) == 0 && offset_of!(Reader, receipt) == 8);
    assert!(offset_of!(Reader, views) == 16);
    assert!(size_of::<CopyOps>() == 48 && align_of::<CopyOps>() == 8);
    assert!(offset_of!(CopyOps, slot) == 0 && offset_of!(CopyOps, reader) == 8);
    assert!(offset_of!(CopyOps, destination) == 16 && offset_of!(CopyOps, access) == 24);
    assert!(offset_of!(CopyOps, copy) == 32 && offset_of!(CopyOps, queue) == 40);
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
                    // SAFETY: The locked queue retains the reader through
                    // this acquire load and any subsequent view queries.
                    let reader = unsafe { (ops.reader)(prior) };
                    let views = if reader.receipt == 0 {
                        // SAFETY: An unpublished job still owns its views.
                        unsafe { reader.views.read() }
                    } else {
                        0
                    };
                    (reader.pass, views)
                },
                // SAFETY: Only query the views returned for this live reader.
                |pass, view| unsafe { (ops.destination)(pass, view) },
                // SAFETY: Receipt acquisition and submission retain the reader.
                |pass, step, value| unsafe { pending.retire_step(pass, step, value) },
                // SAFETY: The source is bound and the current pass cannot retire.
                || pending.wait(unsafe { (ops.access)(context, index) }),
                // SAFETY: The pin survives a wait. End the borrow before fill.
                || unsafe { slot.entry.as_ref() }.map_or(0, Entry::dirty_levels),
                |queued, mask| {
                    let mut source = Surface::default();
                    // SAFETY: The pass still owns this source and destination.
                    // Only queued copies supply writable receipt slots.
                    unsafe {
                        let copy = (ops.copy)(context, index, queued, &mut source);
                        copy.run(ops.queue, &source, mask)
                    }
                },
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
