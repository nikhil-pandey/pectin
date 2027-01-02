//! Private upload.h and storage.h adapters for the current draw.
#![allow(unsafe_code, reason = "native upload buffers and C exports")]

mod planes;

#[cfg(feature = "comparison")]
use crate::compositor::bytes_per_pixel;
use crate::storage::{Binding, Buffer};
use core::ffi::c_void;
use core::ptr::NonNull;
pub(crate) use planes::Upload;
use planes::same_rows;

#[cfg(feature = "comparison")]
// SAFETY: Unique upload.h export for the draw-plan comparison.
#[unsafe(no_mangle)]
extern "C" fn pectin_fmt_bpp(fmt: i32) -> u32 {
    bytes_per_pixel(fmt)
}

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
