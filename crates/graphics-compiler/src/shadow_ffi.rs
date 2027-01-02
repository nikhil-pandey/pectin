//! Native cache storage and shader bindings from graphics/compiler/mfcs_shadow.h.
#![allow(
    unsafe_code,
    reason = "Borrow the compiler's cache records and active view prefixes"
)]

pub(crate) mod acquisition;
mod binding;
pub(crate) use binding::{Compute, Output, Render, Shadows};
pub(crate) mod storage;
mod transfer;

use crate::shadow::JobView;
use core::mem::MaybeUninit;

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
