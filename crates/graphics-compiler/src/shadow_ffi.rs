//! Native cache storage and shader bindings from graphics/compiler/mfcs_shadow.h.
#![allow(
    unsafe_code,
    reason = "Borrow the compiler's cache records and active view prefixes"
)]

pub(crate) mod acquisition;
mod binding;
#[cfg(native_mip_cache)]
pub(crate) use binding::Compute;
pub(crate) use binding::{Output, Shadows};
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

#[cfg(test)]
pub(crate) fn fixture_views(prefix: &[JobView], check: impl FnOnce(&[JobView])) {
    let mut slots: Views = [MaybeUninit::uninit(); 32];
    slots[..prefix.len()].write_copy_of_slice(prefix);
    // SAFETY: Only the checked prefix is initialized, just as it is for
    // a partially populated table of job copies or texture units.
    check(unsafe { active(&slots, prefix.len() as u32) });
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
