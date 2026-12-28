//! C linkage and synchronous string borrows for native/pmic_policy.hpp.
#![allow(unsafe_code, reason = "C symbols and native mailbox string buffers")]

use core::mem::{align_of, offset_of, size_of};

use crate::pmic::{self, Reading};

const _: () = {
    assert!(size_of::<Reading>() == 12 && align_of::<Reading>() == 4);
    assert!(offset_of!(Reading, uv) == 0 && offset_of!(Reading, ua) == 4);
    assert!(offset_of!(Reading, voltage) == 8 && offset_of!(Reading, current) == 9);
};

/// # Safety
/// Each nonempty buffer must be initialized, readable within one allocation
/// and immutable for the duration of the borrow.
unsafe fn bytes<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 || len > isize::MAX as usize {
        return &[];
    }
    // SAFETY: The caller supplies contiguous initialized bytes for 'a. Byte
    // alignment is one, and the checks above enforce the slice size limit.
    unsafe { core::slice::from_raw_parts(ptr, len) }
}

/// # Safety
/// Both input buffers must satisfy bytes() for this call.
// SAFETY: The unique pmic_policy.hpp symbol returns a layout-checked reading by value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_pmic_read(
    text: *const u8,
    text_len: usize,
    rail: *const u8,
    rail_len: usize,
) -> Reading {
    // SAFETY: The native wrapper measured the response, or passed null for no sample.
    let text = unsafe { bytes(text, text_len) };
    // SAFETY: The measured rail name stays readable through this call. Neither slice escapes.
    let rail = unsafe { bytes(rail, rail_len) };
    pmic::read(text, rail)
}

// SAFETY: Unique pmic_policy.hpp symbol taking a layout-checked Reading by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_pmic_paired(reading: Reading) -> bool {
    reading.paired()
}

// SAFETY: Unique pmic_policy.hpp symbol taking a layout-checked Reading by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_pmic_microwatts(reading: Reading) -> u64 {
    reading.microwatts()
}
