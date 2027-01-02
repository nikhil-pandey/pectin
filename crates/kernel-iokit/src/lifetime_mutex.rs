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
    /// Get the boot-lifetime handle, allocating it on the first use.
    /// Leave a competing creator's handle installed and discard only our
    /// private candidate. The slot is initially null and never cleared.
    pub fn published(
        slot: &AtomicPtr<c_void>,
        allocate: impl FnOnce() -> *mut c_void,
        discard: impl FnOnce(*mut c_void),
    ) -> *mut c_void {
        let ready = slot.load(Ordering::Acquire);
        if !ready.is_null() {
            return ready;
        }
        let candidate = allocate();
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
                discard(candidate);
                winner
            }
        }
    }

    /// # Safety
    /// Supply a shared, aligned, initially null slot accessed only atomically.
    /// Each successful allocation must return a fresh initialized lock. The
    /// published handle and its operations stay valid for the entire boot.
    pub(crate) unsafe fn get_or_create(&self) -> *mut c_void {
        // SAFETY: Both clients lend the same live pointer slot.
        let slot = unsafe { AtomicPtr::from_ptr(self.slot) };
        Self::published(
            slot,
            // SAFETY: Allocation is thread-safe and may return null.
            || unsafe { (self.allocate)() },
            // SAFETY: Only this caller saw the losing candidate.
            |candidate| unsafe { (self.discard)(candidate) },
        )
    }

    /// # Safety
    /// Supply a shared, aligned, initially null slot accessed only atomically.
    /// Allocate distinct locks and retain the published handle for the boot.
    /// Use matching IOLock operations on an ordinary thread, without recursion.
    pub unsafe fn acquire(&self) -> Option<impl Drop + '_> {
        // SAFETY: The owner retains this slot and every published lock.
        let handle = unsafe { self.get_or_create() };
        LockGuard::enter(
            handle,
            // SAFETY: This thread may block and does not hold the live lock.
            |handle| unsafe { (self.enter)(handle) },
            // SAFETY: Only successful entry creates a guard. The lock stays
            // live, and the guard cannot transfer to another thread.
            |handle| unsafe { (self.leave)(handle) },
        )
    }
}

// NonNull keeps the guard on its acquiring thread.
#[must_use]
pub struct LockGuard<Leave: Fn(*mut c_void)> {
    handle: NonNull<c_void>,
    leave: Leave,
}

impl<Leave: Fn(*mut c_void)> LockGuard<Leave> {
    /// Enter a published lock and pair it with one leave on the same thread.
    pub fn enter(
        handle: *mut c_void,
        enter: impl FnOnce(*mut c_void),
        leave: Leave,
    ) -> Option<Self> {
        let handle = NonNull::new(handle)?;
        enter(handle.as_ptr());
        Some(Self { handle, leave })
    }
}

impl<Leave: Fn(*mut c_void)> Drop for LockGuard<Leave> {
    fn drop(&mut self) {
        (self.leave)(self.handle.as_ptr());
    }
}
