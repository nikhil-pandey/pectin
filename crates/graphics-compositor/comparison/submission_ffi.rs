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

use crate::submission::Closing;

// SAFETY: Unique by-value export matching submission.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_can_hold(batch: Closing) -> bool {
    batch.can_hold()
}

// SAFETY: Unique by-value export matching submission.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_empty(batch: Closing) -> bool {
    batch.empty()
}

type Context = *mut c_void;

#[repr(C)]
struct Dispatch {
    encode: unsafe extern "C" fn(Context) -> bool,
    destroy: unsafe extern "C" fn(Context),
    wait: unsafe extern "C" fn(Context) -> bool,
    submit: unsafe extern "C" fn(Context) -> u64,
    publish: unsafe extern "C" fn(Context, u64),
    fail: unsafe extern "C" fn(Context, bool),
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Dispatch>() == 48 && align_of::<Dispatch>() == 8);
    assert!(offset_of!(Dispatch, encode) == 0 && offset_of!(Dispatch, destroy) == 8);
    assert!(offset_of!(Dispatch, wait) == 16 && offset_of!(Dispatch, submit) == 24);
    assert!(offset_of!(Dispatch, publish) == 32 && offset_of!(Dispatch, fail) == 40);
};

/// # Safety
/// Supply submission.h callbacks for a live native dispatch under g_lock.
/// They must accept the context synchronously, never unwind and keep the
/// command list and its resources alive after destroying the recording job.
// SAFETY: Unique submission.h export. The context is never borrowed by Rust.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_dispatch_batch(context: Context, ops: Dispatch) {
    submission::dispatch(
        // SAFETY: The caller supplies a closed, nonempty recording job.
        || unsafe { (ops.encode)(context) }.then_some(()),
        // SAFETY: Recording storage is released once, after the encoding attempt.
        || unsafe { (ops.destroy)(context) },
        // SAFETY: Runs only after successful encoding with the list still live.
        |_| unsafe { (ops.wait)(context) }.then_some(()),
        // SAFETY: All required dependencies were checked immediately before submission.
        |_, ()| (unsafe { (ops.submit)(context) }, false),
        // SAFETY: Receipts are published only for a successful submission.
        |_, (), receipt, _| unsafe { (ops.publish)(context, receipt) },
        // SAFETY: The context identifies the failed operation under the caller's lock.
        |route| unsafe { (ops.fail)(context, route.is_none()) },
    );
}
