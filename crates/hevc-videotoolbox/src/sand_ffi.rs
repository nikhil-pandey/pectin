//! Native surface borrows for media/hevc/src/sand.h.
#![allow(
    unsafe_code,
    reason = "Borrow completed decoder and locked CoreVideo buffers"
)]

use crate::engine_client::{Planes, Sand};
use core::slice;

/// # Safety
/// Both aligned descriptors must be initialized and stable. The input mapping
/// must contain bytes readable after DMA completion and cache synchronization.
/// Each plane must cover the rows accepted by Sand::bands at its stride. The output bands
/// must be exclusively writable and disjoint from each other and all inputs.
pub(crate) unsafe fn convert(picture: &Sand, out: &Planes, from: u32, to: u32) -> bool {
    let Some(bands) = picture.bands(out.stride, from, to) else {
        return false;
    };
    if picture.base.is_null()
        || picture.bytes > isize::MAX as usize
        || out.plane.iter().any(|p| p.is_null())
    {
        return false;
    }
    // SAFETY: The caller lends a single synchronized, initialized frame mapping.
    let src = unsafe { slice::from_raw_parts(picture.base, picture.bytes) };
    for (plane, band) in out.plane.into_iter().zip(bands) {
        // SAFETY: The offsets and lengths are checked above. Borrow only this
        // band's rows so other bands can run in parallel. Padding may be uninitialized.
        let dst =
            unsafe { slice::from_raw_parts_mut(plane.add(band.output_offset), band.output_size) };
        if picture.convert(&band, src, dst).is_none() {
            return false;
        }
    }
    true
}
