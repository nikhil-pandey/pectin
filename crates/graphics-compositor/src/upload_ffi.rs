//! Private upload.h and storage.h adapters for the current draw.
#![allow(unsafe_code, reason = "native upload buffers and C exports")]

use crate::compositor::{Image, bytes_per_pixel, rows};
use crate::storage::{Binding, Buffer};
use core::ffi::c_void;
use core::ptr::NonNull;

#[cfg(feature = "comparison")]
// SAFETY: Each pectin_* symbol below has one definition and matches upload.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_fmt_bpp(fmt: i32) -> u32 {
    bytes_per_pixel(fmt)
}

#[cfg(feature = "comparison")]
// SAFETY: The by-value image matches struct pectin_image.
#[unsafe(no_mangle)]
extern "C" fn pectin_second_rows(image: Image) -> u32 {
    image.second_rows()
}

#[cfg(feature = "comparison")]
// SAFETY: The by-value image matches struct pectin_image.
#[unsafe(no_mangle)]
extern "C" fn pectin_second_bytes(image: Image) -> u32 {
    image.second_bytes()
}

#[cfg(feature = "comparison")]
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
#[cfg(feature = "comparison")]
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
    let upload = Upload {
        image,
        pitch: src_pitch,
        second_pitch: second_src_pitch,
        pixels: src,
        second,
    };
    // SAFETY: The caller supplies a disjoint staging allocation for both planes.
    unsafe { upload.copy_to(dst, pitch, offset, second_pitch) }
}

impl Upload {
    /// # Safety
    /// Keep each source row readable and disjoint from this reserved staging
    /// region, including the padding copied for matching pitches.
    unsafe fn copy_to(self, dst: *mut u8, pitch: u32, offset: u32, second_pitch: u32) {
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
/// Both buffers must remain readable and stable for the active
/// bytes of every row. Neither padding nor a previous client pointer is read.
#[cfg(feature = "comparison")]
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
    // SAFETY: The comparison supplies both active row ranges for the call.
    unsafe { same_rows(packed, stride, source, pitch, bytes, height) }
}

/// # Safety
/// Keep both ranges stable and readable for the active bytes of each row.
unsafe fn same_rows(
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

/// # Safety
/// The binding names a live native BO with an initialized map field and
/// a validated staging range at its offset whenever mapped.
unsafe fn mapping(binding: Binding) -> Option<(NonNull<Buffer>, *mut u8)> {
    let bo = binding.buffer?.cast::<Buffer>();
    // SAFETY: Read only the allocator's mapping field. Never borrow the
    // whole BO or assume its mapped pixels and padding are initialized.
    let base = unsafe { (*bo.as_ptr()).map }?;
    // SAFETY: The staging reservation fits this mapping, including both planes.
    Some((bo, unsafe {
        base.cast::<u8>().as_ptr().add(binding.offset as usize)
    }))
}

/// # Safety
/// Under g_lock, supply the matched live snapshot and validated current
/// client planes, stable and readable for their active rows throughout.
pub(crate) unsafe fn same_upload(binding: Binding, source: Upload) -> bool {
    // SAFETY: The matching snapshot retains its BO and validated layout.
    let Some((_, packed)) = (unsafe { mapping(binding) }) else {
        return false;
    };
    source.image.matches(
        // SAFETY: The client and snapshot have identical active dimensions.
        |bytes, rows| unsafe {
            same_rows(
                packed,
                binding.pitch,
                source.pixels,
                source.pitch,
                bytes,
                rows,
            )
        },
        // SAFETY: Called only for a validated second plane. The offset lies
        // in the packed allocation and the client supplies its own pitch.
        |bytes, rows| unsafe {
            same_rows(
                packed.add(binding.alpha_offset as usize),
                binding.alpha_pitch,
                source.second,
                source.second_pitch,
                bytes,
                rows,
            )
        },
    )
}

/// # Safety
/// Supply the allocated staging BO and validated, disjoint current client
/// rows under g_lock. The packed range must be free of GPU readers. A
/// non-null client must own the supplied IOKit BO through synchronization.
pub(crate) unsafe fn copy_upload(
    binding: Binding,
    source: Upload,
    cache: bool,
    client: *mut c_void,
) -> bool {
    // SAFETY: This binding comes from the reservation for this exact upload.
    let Some((bo, packed)) = (unsafe { mapping(binding) }) else {
        return false;
    };
    // SAFETY: Source pitches cover each active row and the reservation
    // includes padding copied for equal pitches. Both planes finish before sync.
    unsafe {
        source.copy_to(
            packed,
            binding.pitch,
            binding.alpha_offset,
            binding.alpha_pitch,
        )
    }
    // Ordinary uploads are synchronized by the job. The persistent cache
    // marks its BO no_sync and must complete its own IOKit sync first.
    if !cache || client.is_null() {
        return true;
    }
    // SAFETY: Both planes are complete and the locked IOKit client owns
    // the BO. Only its initialized handle and size fields are read.
    unsafe {
        let bo = bo.as_ptr();
        crate::v3d::cache_sync(client, (*bo).handle, (*bo).size)
    }
}

#[cfg(feature = "comparison")]
/// # Safety
/// Keep both validated client planes and the matched snapshot live under g_lock.
// SAFETY: Unique storage.h export for the mfws.c comparison.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_same_upload(binding: Binding, source: Upload) -> bool {
    // SAFETY: The native adapter retains the snapshot and current client.
    unsafe { same_upload(binding, source) }
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply the idle mapped staging range and validated sources as for copy_upload.
// SAFETY: Unique storage.h export for the mfws.c comparison.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_copy_upload(
    binding: Binding,
    source: Upload,
    cache: bool,
    client: *mut c_void,
) -> bool {
    // SAFETY: The fixture supplies the owning client for a cached IOKit BO.
    unsafe { copy_upload(binding, source, cache, client) }
}
