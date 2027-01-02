//! Itanium virtual method tables from kernel/runtime/vma2_kpi.hpp.
#![allow(unsafe_code, reason = "boot-owned dispatch tables supplied by XNU")]

use core::ffi::c_void;
use core::ptr;

const PREFIX: usize = 2;

/// The source starts at the signed top adjustment and type information.
/// Preserve both words, then return the first virtual method to the caller.
///
/// # Safety
/// Supply two prefix words followed by `count` readable 64-bit entries.
/// The allocator must return null or fresh, disjoint, 8-byte aligned storage
/// for the requested byte count. Retain it while installed and until the last
/// access. Published tables remain live throughout this boot.
pub unsafe fn duplicate(
    original: *const u64,
    count: u32,
    allocate: impl FnOnce(usize) -> *mut c_void,
) -> *mut u64 {
    let words = count as usize + PREFIX;
    let copy = allocate(words * size_of::<u64>()).cast::<u64>();
    if copy.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: The native caller supplies the complete table including
    // its prefix. The new aligned allocation is disjoint and boot-owned.
    unsafe {
        // A variable-sized bulk copy pulls in a toolchain memcpy that
        // clobbers XNU's reserved x18. Keep the table transfer word-wise.
        for index in 0..words {
            copy.add(index).write_volatile(original.add(index).read());
        }
        copy.add(PREFIX)
    }
}
