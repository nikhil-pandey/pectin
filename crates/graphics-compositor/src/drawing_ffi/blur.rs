//! Allocate the slot's private GPU-written blur buffer.
#![allow(unsafe_code, reason = "initialize the new device allocation")]

use crate::storage::Buffer;
use core::ffi::CStr;
use core::ptr::NonNull;

/// # Safety
/// The allocator must return a new, exclusively owned BO on success.
pub(crate) unsafe fn allocate(
    bytes: u32,
    create: impl FnOnce(u32, &CStr, bool) -> Option<NonNull<Buffer>>,
) -> Option<NonNull<Buffer>> {
    let bo = create(bytes, c"mfws_blur", false)?;
    // SAFETY: Allocation transfers exclusive ownership to this slot. Only
    // the GPU writes the buffer, so there is no CPU mapping to synchronize.
    unsafe { (*bo.as_ptr()).no_sync = true };
    Some(bo)
}
