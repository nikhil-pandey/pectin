// SPDX-License-Identifier: MIT
//! Boot-lifetime lock publication from platform/bcm2712/lifetime_mutex.hpp at d5565395.
#![allow(
    unsafe_code,
    reason = "Borrowed lock slot and native IOLock operations"
)]

use core::ffi::c_void;
use core::mem::offset_of;
use core::ptr::{self, NonNull};
use core::sync::atomic::{AtomicPtr, Ordering};

// Display and audio use the same slot even when linked from separate archives.
#[repr(C)]
pub struct LifetimeMutex {
    slot: *mut *mut c_void,
    allocate: unsafe extern "C" fn() -> *mut c_void,
    discard: unsafe extern "C" fn(*mut c_void),
    enter: unsafe extern "C" fn(*mut c_void),
    leave: unsafe extern "C" fn(*mut c_void),
}

const _: () = {
    assert!(size_of::<AtomicPtr<c_void>>() == 8 && align_of::<AtomicPtr<c_void>>() == 8);
    assert!(size_of::<LifetimeMutex>() == 40 && align_of::<LifetimeMutex>() == 8);
    assert!(offset_of!(LifetimeMutex, slot) == 0 && offset_of!(LifetimeMutex, allocate) == 8);
    assert!(offset_of!(LifetimeMutex, discard) == 16 && offset_of!(LifetimeMutex, enter) == 24);
    assert!(offset_of!(LifetimeMutex, leave) == 32);
};

impl LifetimeMutex {
    /// # Safety
    /// Supply a shared, aligned, initially null slot accessed only atomically.
    /// Each successful allocation must return a fresh initialized lock. The
    /// published handle and its operations stay valid for the entire boot.
    pub(crate) unsafe fn get_or_create(&self) -> *mut c_void {
        // SAFETY: Both clients lend the same live pointer slot.
        let slot = unsafe { AtomicPtr::from_ptr(self.slot) };
        let ready = slot.load(Ordering::Acquire);
        if !ready.is_null() {
            return ready;
        }
        // SAFETY: Allocation is thread-safe and may return null.
        let candidate = unsafe { (self.allocate)() };
        if candidate.is_null() {
            return slot.load(Ordering::Acquire);
        }
        match slot.compare_exchange(
            ptr::null_mut(),
            candidate,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => candidate,
            Err(winner) => {
                // SAFETY: Only this caller saw the losing candidate. A strong
                // exchange fails only after publication by another thread.
                unsafe { (self.discard)(candidate) };
                winner
            }
        }
    }

    /// # Safety
    /// Supply a shared, aligned, initially null slot accessed only atomically.
    /// Allocate distinct locks and retain the published handle for the boot.
    /// Use matching IOLock operations on an ordinary thread, without recursion.
    pub unsafe fn acquire(&self) -> Option<LockGuard<'_>> {
        // SAFETY: The owner retains this slot and every published lock.
        let handle = NonNull::new(unsafe { self.get_or_create() })?;
        // SAFETY: This thread may block and does not hold the lock.
        unsafe { (self.enter)(handle.as_ptr()) };
        Some(LockGuard {
            owner: self,
            handle,
        })
    }
}

// NonNull keeps the guard on its acquiring thread.
#[must_use]
pub struct LockGuard<'a> {
    owner: &'a LifetimeMutex,
    handle: NonNull<c_void>,
}

impl Drop for LockGuard<'_> {
    fn drop(&mut self) {
        // SAFETY: Only a successful enter creates a guard. The published
        // lock remains live and the guard cannot transfer to another thread.
        unsafe { (self.owner.leave)(self.handle.as_ptr()) };
    }
}
