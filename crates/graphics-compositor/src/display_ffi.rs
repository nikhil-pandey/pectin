//! Native display.h ABI. All table and job accesses occur under g_lock.
#![allow(
    unsafe_code,
    reason = "Export display plans and borrow the native pairing table"
)]

use crate::display::{Displays, Pair};
#[cfg(feature = "comparison")]
use crate::validation::Surface;
#[cfg(not(feature = "comparison"))]
use crate::{display::Scanout, drawing_ffi::Source, storage};
#[cfg(feature = "comparison")]
use crate::{
    display::{self, Conversion, Output, Presentation, Scanout, Target},
    draw_plan::{Progress, Room},
    storage::Handle,
};
#[cfg(feature = "comparison")]
use core::ffi::c_void;

#[cfg(not(feature = "comparison"))]
impl Scanout {
    pub(crate) fn raster(&self, bo: *mut storage::Buffer) -> crate::v3d::Surface {
        crate::v3d::raster(
            bo.cast(),
            self.offset,
            self.width,
            self.height,
            self.pitch,
            crate::v3d::BGRA8_UNORM,
        )
    }
}

#[cfg(feature = "comparison")]
// SAFETY: Unique by-value export matching display.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_same_target(a: Target, b: Target) -> bool {
    a == b
}

#[cfg(not(feature = "comparison"))]
/// # Safety
/// Under g_lock, lend the table exclusively and supply live display
/// descriptors with active storage fields. Only an accepted pair needs
/// complete layouts. Keep the BO live until removal or replacement.
pub(crate) unsafe fn attach_scanout(table: &mut Displays, src: *const Source, bgra: *const Source) {
    // SAFETY: Only the BGRA surface needs storage bounds for validation.
    let (source, display) = unsafe { (Source::display_fields(src), Source::display_storage(bgra)) };
    table.attach(source, display, || {
        // SAFETY: Both complete layouts are available after validation.
        unsafe {
            Pair {
                source: Source::target(src),
                scanout: Source::scanout(bgra),
            }
        }
    });
}

#[cfg(feature = "comparison")]
/// # Safety
/// Under g_lock, lend the table exclusively and supply the two live surfaces
/// described by source and display. The synchronous layout callback reads
/// only those surfaces. Keep the accepted BO live until removal or replacement.
// SAFETY: Unique definition matching display.h and its checked pair layout.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_attach_scanout(
    table: &mut Displays,
    source: Surface,
    display: Surface,
    src: *const c_void,
    bgra: *const c_void,
    layout: unsafe extern "C" fn(*const c_void, *const c_void) -> Pair,
) {
    table.attach(source, display, || {
        // SAFETY: Only an accepted pair needs initialized raster and BO fields.
        unsafe { layout(src, bgra) }
    });
}

#[cfg(feature = "comparison")]
/// # Safety
/// Lend the initialized table exclusively. Supply a validated scanout pair
/// and keep its BO live until the pair has been removed or replaced.
// SAFETY: Unique definition matching display.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pair_scanout(table: &mut Displays, source: Target, scanout: Scanout) {
    table.pair(Pair { source, scanout });
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply the initialized table and use the result, if any, only until
/// unlocking or changing the table, whichever happens first.
// SAFETY: Unique definition matching display.h. A missing pair maps to null.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_find_scanout(table: &Displays, target: Target) -> Option<&Scanout> {
    table.find(&target)
}

#[cfg(feature = "comparison")]
/// # Safety
/// Lend the initialized table exclusively after flushing affected jobs.
// SAFETY: Unique definition matching display.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_forget_scanout(table: &mut Displays, handle: u32) {
    table.forget(handle);
}

#[cfg(feature = "comparison")]
// SAFETY: Unique by-value export matching display.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_display_in_use(output: Output, handle: u32) -> bool {
    output.uses(handle)
}

#[cfg(feature = "comparison")]
// SAFETY: Unique by-value export matching display.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_presentation(
    output: Output,
    open: Target,
    source: Target,
    display: u32,
    count: i32,
) -> Presentation {
    output.present(&open, &source, display, count)
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply the initialized room snapshot and its count live job BO pointers
/// under g_lock. The resulting handles remain borrowed from the slot.
// SAFETY: Unique definition matching display.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_conversion(room: &Room, bos: *const Handle) -> Conversion {
    let buffers = if !room.active || room.count == 0 {
        &[]
    } else {
        // SAFETY: The caller provides the initialized prefix of the job's BO
        // array. We compare the pointers without accessing the BOs.
        unsafe { core::slice::from_raw_parts(bos, room.count as usize) }
    };
    display::conversion(room, buffers)
}

#[cfg(feature = "comparison")]
/// # Safety
/// Lend the initialized progress exclusively after encoding the indicated
/// display.h operation. The discriminant must be a PECTIN_PRESENT_* value.
// SAFETY: Unique definition matching display.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_record_display(progress: &mut Progress, mode: Presentation) {
    mode.record(progress);
}
