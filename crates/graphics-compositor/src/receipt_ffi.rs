//! Release a pass receipt to its AIR owner.
#![allow(
    unsafe_code,
    reason = "The native pass lends an aligned uint64_t receipt"
)]

use crate::recording::Receipt;
use core::sync::atomic::{AtomicU64, Ordering};

/// # Safety
/// The aligned shared receipt must be live and writable through this store.
pub(crate) unsafe fn deliver(receipt: Receipt, value: u64) {
    // SAFETY: mfcs.c's rp_retire_step uses the matching acquire load. End this
    // borrow at the release store, after which the owner may free its pass.
    unsafe { AtomicU64::from_ptr(receipt.as_ptr()).store(value, Ordering::Release) }
}

const _: () = {
    assert!(size_of::<AtomicU64>() == 8 && align_of::<AtomicU64>() == 8);
};

#[cfg(test)]
pub(crate) fn deliver_checked(address: Receipt, value: u64, live: &[AtomicU64]) {
    let slot = live
        .iter()
        .find(|slot| slot.as_ptr() == address.as_ptr())
        .expect("receipt belongs to this recording");
    // SAFETY: Reborrow the matching live atomic so a bad address from the
    // recording cannot turn a test failure into an invalid pointer access.
    unsafe { deliver(Receipt::new(slot.as_ptr()).unwrap(), value) };
}
