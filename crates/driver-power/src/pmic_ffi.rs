//! C linkage and synchronous string borrows for native/pmic_policy.hpp.
#![allow(unsafe_code, reason = "C symbols and native mailbox string buffers")]

use core::ffi::{CStr, c_char};
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::ptr;

use crate::pmic::{self, Reading};

#[repr(C)]
pub struct Rail {
    name: *const c_char,
    power: u64,
    uv: u32,
    ua: u32,
    voltage: bool,
    current: bool,
    paired: bool,
}

const _: () = {
    assert!(size_of::<Reading>() == 12 && align_of::<Reading>() == 4);
    assert!(offset_of!(Reading, uv) == 0 && offset_of!(Reading, ua) == 4);
    assert!(offset_of!(Reading, voltage) == 8 && offset_of!(Reading, current) == 9);
    assert!(size_of::<Rail>() == 32 && align_of::<Rail>() == 8);
    assert!(offset_of!(Rail, name) == 0 && offset_of!(Rail, power) == 8);
    assert!(offset_of!(Rail, uv) == 16 && offset_of!(Rail, ua) == 20);
    assert!(offset_of!(Rail, voltage) == 24 && offset_of!(Rail, current) == 25);
    assert!(offset_of!(Rail, paired) == 26 && pmic::RAILS.len() == 14);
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
/// The reply must satisfy bytes() for this call. Supply separate exclusive
/// storage for all 14 rails. Returned names are immutable static strings or null.
// SAFETY: The mailbox owner lends a measured response and a local rail array.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_pmic_sample(
    text: *const u8,
    len: usize,
    out: &mut [MaybeUninit<Rail>; pmic::RAILS.len()],
) {
    // SAFETY: gencmd initialized the measured bytes or the caller supplied null.
    let text = unsafe { bytes(text, len) };
    for (slot, (name, reading)) in out.iter_mut().zip(pmic::sample(text)) {
        slot.write(Rail {
            name: name.map_or(ptr::null(), CStr::as_ptr),
            power: reading.microwatts(),
            uv: reading.uv,
            ua: reading.ua,
            voltage: reading.voltage,
            current: reading.current,
            paired: reading.paired(),
        });
    }
}

/// # Safety
/// Both input buffers must satisfy bytes() for this call.
#[cfg(not(target_os = "none"))]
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

#[cfg(not(target_os = "none"))]
// SAFETY: Unique pmic_policy.hpp symbol taking a layout-checked Reading by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_pmic_paired(reading: Reading) -> bool {
    reading.paired()
}

#[cfg(not(target_os = "none"))]
// SAFETY: Unique pmic_policy.hpp symbol taking a layout-checked Reading by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_pmic_microwatts(reading: Reading) -> u64 {
    reading.microwatts()
}
