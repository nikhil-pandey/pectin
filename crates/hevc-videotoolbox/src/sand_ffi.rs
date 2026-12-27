//! Native surface borrows for media/hevc/src/sand.h.
#![allow(
    unsafe_code,
    reason = "Borrow completed decoder and locked CoreVideo buffers"
)]

use crate::sand::Geometry;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::slice;

#[repr(C)]
struct Picture {
    base: *const u8,
    bytes: usize,
    geometry: Geometry,
}

#[repr(C)]
struct Planes {
    plane: [*mut MaybeUninit<u8>; 2],
    stride: [usize; 2],
}

const _: () = {
    assert!(size_of::<Picture>() == 48 && align_of::<Picture>() == 8);
    assert!(offset_of!(Picture, base) == 0);
    assert!(offset_of!(Picture, bytes) == 8);
    assert!(offset_of!(Picture, geometry.pitch) == 16);
    assert!(offset_of!(Picture, geometry.chroma) == 20);
    assert!(offset_of!(Picture, geometry.depth) == 24);
    assert!(offset_of!(Picture, geometry.x) == 28);
    assert!(offset_of!(Picture, geometry.y) == 32);
    assert!(offset_of!(Picture, geometry.width) == 36);
    assert!(offset_of!(Picture, geometry.height) == 40);
    assert!(size_of::<Planes>() == 32 && align_of::<Planes>() == 8);
    assert!(offset_of!(Planes, plane) == 0);
    assert!(offset_of!(Planes, stride) == 16);
};

/// # Safety
/// Both aligned descriptors must be initialized and stable. The input mapping
/// must contain bytes readable after DMA completion and cache synchronization.
/// Each plane must cover the requested rows at its stride. The output bands
/// must be exclusively writable and disjoint from each other and all inputs.
// SAFETY: engine.c waits and syncs the frame before provider.c locks the output
// pixel buffer. Both remain in use until this sand.h entry point returns.
#[unsafe(no_mangle)]
unsafe extern "C" fn sand_convert(picture: &Picture, out: &Planes, from: u32, to: u32) -> bool {
    let geometry = &picture.geometry;
    let Some(bands) = geometry.bands(picture.bytes, out.stride, from, to) else {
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
        if geometry.convert(&band, src, dst).is_none() {
            return false;
        }
    }
    true
}
