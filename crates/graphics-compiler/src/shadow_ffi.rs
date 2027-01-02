//! Private cache policy exports from graphics/compiler/mfcs_shadow.h.
#![allow(unsafe_code, reason = "C ABI exports for compiler-owned cache records")]

pub(crate) mod acquisition;
mod binding;
#[cfg(native_mip_cache)]
pub(crate) use binding::Compute;
pub(crate) use binding::{Output, Shadows};
#[cfg(feature = "comparison")]
mod comparison;
pub(crate) mod storage;
mod transfer;

use crate::shadow::JobView;
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};

pub(crate) type Views = [MaybeUninit<JobView>; 32];

/// # Safety
/// Only the first count entries may be read and must be initialized.
pub(crate) unsafe fn active(views: &Views, count: u32) -> &[JobView] {
    let prefix = &views[..count as usize];
    // SAFETY: The caller initialized the entire checked prefix.
    unsafe { prefix.assume_init_ref() }
}

#[repr(C)]
struct Status {
    pending: u32,
    ticket: bool,
    queued_compute: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Reader {
    pass: *mut c_void,
    receipt: u64,
    views: *const u32,
    slots: *const binding::Render,
}

#[repr(C)]
pub(crate) struct CopyOps {
    status: unsafe extern "C" fn(*mut c_void) -> Status,
    reader: unsafe extern "C" fn(u32) -> Reader,
}

const _: () = {
    assert!(size_of::<Status>() == 8 && align_of::<Status>() == 4);
    assert!(offset_of!(Status, pending) == 0 && offset_of!(Status, ticket) == 4);
    assert!(offset_of!(Status, queued_compute) == 5);
    assert!(size_of::<Reader>() == 32 && align_of::<Reader>() == 8);
    assert!(offset_of!(Reader, pass) == 0 && offset_of!(Reader, receipt) == 8);
    assert!(offset_of!(Reader, views) == 16 && offset_of!(Reader, slots) == 24);
    assert!(size_of::<CopyOps>() == 16 && align_of::<CopyOps>() == 8);
    assert!(offset_of!(CopyOps, status) == 0 && offset_of!(CopyOps, reader) == 8);
};
