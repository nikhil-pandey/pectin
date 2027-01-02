//! CPU upload rows, independent of the native buffer allocator.
#![allow(unsafe_code, reason = "Client rows may contain unwritten padding")]

#[cfg(test)]
#[path = "planes/tests.rs"]
mod tests;

use crate::compositor::{Image, bytes_per_pixel, rows};

/// # Safety
/// For each row the source and destination must be disjoint and accessible
/// for the active bytes, including padding when the pitches match.
unsafe fn copy_plane(
    dst: *mut u8,
    stride: u32,
    src: *const u8,
    pitch: u32,
    bytes: u32,
    height: u32,
) {
    let width = if stride == pitch { stride } else { bytes };
    for (d, s, n) in rows(stride, pitch, width, height) {
        if n != 0 {
            // SAFETY: Offsets use the validated per-plane pitches. Raw copy allows uninitialized padding.
            unsafe { src.add(s).copy_to_nonoverlapping(dst.add(d), n) };
        }
    }
}

impl Upload {
    /// # Safety
    /// Keep each source row readable and disjoint from this reserved staging
    /// region, including the padding copied for matching pitches.
    pub(super) unsafe fn copy_to(self, dst: *mut u8, pitch: u32, offset: u32, second_pitch: u32) {
        let image = self.image;
        let bytes = image.width * bytes_per_pixel(image.fmt);
        // SAFETY: First plane fits the allocation, including padding for a matching pitch.
        unsafe { copy_plane(dst, pitch, self.pixels, self.pitch, bytes, image.height) };
        if image.two_planes() && !self.second.is_null() {
            // SAFETY: The second plane starts at the reserved offset in the same allocation.
            unsafe {
                copy_plane(
                    dst.add(offset as usize),
                    second_pitch,
                    self.second,
                    self.second_pitch,
                    image.second_bytes(),
                    image.second_rows(),
                )
            };
        }
    }
}

// SAFETY: Matches string.h on both targets. Client buffers may have unwritten
// regions outside the sampled rectangle, so never construct Rust byte slices.
unsafe extern "C" {
    fn memcmp(left: *const core::ffi::c_void, right: *const core::ffi::c_void, len: usize) -> i32;
}

/// # Safety
/// Keep both ranges stable and readable for the active bytes of each row.
pub(super) unsafe fn same_rows(
    packed: *const u8,
    stride: u32,
    source: *const u8,
    pitch: u32,
    bytes: u32,
    height: u32,
) -> bool {
    rows(stride, pitch, bytes, height).all(|(d, s, n)| {
        // SAFETY: mfws.c owns the snapshot and holds the current source for this comparison.
        n == 0 || unsafe { memcmp(packed.add(d).cast(), source.add(s).cast(), n) == 0 }
    })
}

#[repr(C)]
pub(crate) struct Upload {
    pub(crate) image: Image,
    pub(crate) pitch: u32,
    pub(crate) second_pitch: u32,
    pub(crate) pixels: *const u8,
    pub(crate) second: *const u8,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Upload>() == 48 && align_of::<Upload>() == 8);
    assert!(offset_of!(Upload, image) == 0 && offset_of!(Upload, pitch) == 20);
    assert!(offset_of!(Upload, second_pitch) == 24 && offset_of!(Upload, pixels) == 32);
    assert!(offset_of!(Upload, second) == 40);
};
