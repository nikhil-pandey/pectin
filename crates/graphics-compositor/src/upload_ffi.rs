//! Private ABI declared in graphics/compositor/upload.h.
#![allow(unsafe_code, reason = "native upload buffers and C exports")]

use crate::compositor::{Image, bytes_per_pixel, rows};

// SAFETY: Each pectin_* symbol below has one definition and matches upload.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_fmt_bpp(fmt: i32) -> u32 {
    bytes_per_pixel(fmt)
}

// SAFETY: The by-value image matches struct pectin_image.
#[unsafe(no_mangle)]
extern "C" fn pectin_second_rows(image: Image) -> u32 {
    image.second_rows()
}

// SAFETY: The by-value image matches struct pectin_image.
#[unsafe(no_mangle)]
extern "C" fn pectin_second_bytes(image: Image) -> u32 {
    image.second_bytes()
}

/// # Safety
/// Non-null output pointers must each be writable for one aligned uint32_t.
// SAFETY: Unique C export declared in upload.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_upload_size(
    image: Image,
    pitch: *mut u32,
    offset: *mut u32,
    second_pitch: *mut u32,
) -> u64 {
    let Some(layout) = image.layout() else {
        return 0;
    };
    for (out, value) in [
        (pitch, layout.pitch),
        (offset, layout.offset),
        (second_pitch, layout.second_pitch),
    ] {
        if !out.is_null() {
            // SAFETY: Caller supplies writable outputs. Preserve C store order even if aliased.
            unsafe { out.write(value) };
        }
    }
    layout.size
}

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

/// # Safety
/// mfws.c validates source extents and reserves a separate writable staging
/// allocation using the layout from pectin_upload_size before calling.
// SAFETY: Unique C export declared in upload.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_copy_planes(
    image: Image,
    dst: *mut u8,
    pitch: u32,
    offset: u32,
    second_pitch: u32,
    src: *const u8,
    src_pitch: u32,
    second: *const u8,
    second_src_pitch: u32,
) {
    let bytes = image.width * bytes_per_pixel(image.fmt);
    // SAFETY: First plane fits the allocation, including padding for a matching pitch.
    unsafe { copy_plane(dst, pitch, src, src_pitch, bytes, image.height) };
    if image.two_planes() && !second.is_null() {
        // SAFETY: The second plane starts at the reserved offset in the same allocation.
        unsafe {
            copy_plane(
                dst.add(offset as usize),
                second_pitch,
                second,
                second_src_pitch,
                image.second_bytes(),
                image.second_rows(),
            )
        };
    }
}

// SAFETY: Matches string.h on both targets. Client buffers may have unwritten
// regions outside the sampled rectangle, so never construct Rust byte slices.
unsafe extern "C" {
    fn memcmp(left: *const core::ffi::c_void, right: *const core::ffi::c_void, len: usize) -> i32;
}

/// # Safety
/// Both buffers must remain readable and stable for the active
/// bytes of every row. Neither padding nor a previous client pointer is read.
// SAFETY: Unique C export declared in upload.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_same_rows(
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
