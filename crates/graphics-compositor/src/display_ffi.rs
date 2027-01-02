//! Native display.h ABI. All table and job accesses occur under g_lock.
#![allow(
    unsafe_code,
    reason = "Export display plans and borrow the native pairing table"
)]

#[cfg(feature = "comparison")]
use crate::display::{Displays, Pair, Target};
#[cfg(feature = "comparison")]
use crate::validation::Surface;
#[cfg(not(feature = "comparison"))]
use crate::{display::Scanout, storage};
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
