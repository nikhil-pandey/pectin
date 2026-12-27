//! Native queue adapters. Mutex ownership and atomic publication remain in C.
#![allow(
    unsafe_code,
    reason = "Unique exports and synchronous native queue callback"
)]

use crate::submission::{self, Recovery, Slots};
use core::ffi::c_void;

// SAFETY: Unique submission.h export with checked Slots layout.
#[unsafe(no_mangle)]
extern "C" fn pectin_park(slots: Slots) -> Slots {
    slots.park()
}

// SAFETY: Unique submission.h export with checked Slots layout.
#[unsafe(no_mangle)]
extern "C" fn pectin_submitted(slots: Slots) -> Slots {
    slots.submitted()
}

// SAFETY: Unique submission.h export with checked Slots layout.
#[unsafe(no_mangle)]
extern "C" fn pectin_restore(slots: Slots) -> Slots {
    slots.restore()
}

// SAFETY: Unique submission.h export with checked Recovery layout.
#[unsafe(no_mangle)]
extern "C" fn pectin_failure(state: Recovery, now: u64) -> Recovery {
    state.failed(now)
}

/// # Safety
/// The caller holds g_lock and supplies a start in 0..=NSUB. The callback
/// accepts every slot and the supplied context, which may be null. It must
/// return synchronously and leave the lock held.
// SAFETY: Unique submission.h export matching the native callback type.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_visit_slots(
    start: i32,
    context: *const c_void,
    visit: unsafe extern "C" fn(*const c_void, i32),
) {
    submission::visit(start, |index| {
        // SAFETY: Every index is within the queue, and context is passed through unchanged.
        unsafe { visit(context, index) }
    });
}
