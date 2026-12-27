//! Private compile queue ABI from mfcs_render.h.
#![allow(
    unsafe_code,
    reason = "Borrow the intrusive job list protected by g_rpq_lock"
)]

use crate::schedule::{self, Action, Request, Translation, Variant};
use core::ffi::c_void;
use core::mem::offset_of;
use core::ptr::null_mut;

// SAFETY: Unique by-value export. Native discriminants are checked in mfcs_render.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_translation_action(
    state: Translation,
    request: Request,
    destroyed: bool,
) -> Action {
    state.action(request, destroyed)
}

// SAFETY: Unique by-value export matching mfcs_render.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_variant_action(
    state: Variant,
    request: Request,
    ok: bool,
    destroyed: bool,
) -> Action {
    state.action(request, ok, destroyed)
}

/// # Safety
/// Supply a non-unwinding callback returning the active CPU count or zero on failure.
// SAFETY: Unique definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_compile_threads(
    setting: i32,
    configured: u32,
    active: unsafe extern "C" fn() -> i32,
) -> u32 {
    // SAFETY: The native query has no arguments and borrows no queue state.
    schedule::thread_limit(setting, configured, || unsafe { active() })
}

// C allocates the job and retains its pipeline until the worker or cancelling
// thread has processed it. Rust never dereferences the payload pointers.
#[repr(C)]
struct Job {
    next: *mut Job,
    pipeline: *mut c_void,
    variant: *mut c_void,
}

#[repr(C)]
#[derive(Default)]
struct Queue {
    head: *mut Job,
    tail: *mut Job,
}

const _: () = {
    assert!(size_of::<Job>() == 24 && align_of::<Job>() == 8);
    assert!(
        offset_of!(Job, next) == 0
            && offset_of!(Job, pipeline) == 8
            && offset_of!(Job, variant) == 16
    );
    assert!(size_of::<Queue>() == 16 && align_of::<Queue>() == 8);
    assert!(offset_of!(Queue, head) == 0 && offset_of!(Queue, tail) == 8);
};

/// # Safety
/// Exclusively own the initialized queue and all its live, disjoint nodes under
/// the queue lock. The new job must be initialized, unlinked, disjoint from the
/// list and kept alive and untouched until returned by pop or drain.
// SAFETY: Sole definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_compile_push(queue: &mut Queue, job: *mut Job) {
    if queue.tail.is_null() {
        queue.head = job;
    } else {
        // SAFETY: The live tail is exclusively held and the new node is disjoint.
        unsafe { (*queue.tail).next = job };
    }
    queue.tail = job;
}

/// # Safety
/// Hold the queue lock and exclusively own the initialized queue and all
/// linked jobs. Only the removed job transfers to the caller.
// SAFETY: Sole definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_compile_pop(queue: &mut Queue) -> *mut Job {
    let job = queue.head;
    if !job.is_null() {
        // SAFETY: The live head has an initialized next field under the lock.
        queue.head = unsafe { (*job).next };
        if queue.head.is_null() {
            queue.tail = null_mut();
        }
    }
    job
}

/// # Safety
/// Exclusively own the queue under its lock. The caller takes ownership of
/// the complete detached list and must release every job and pipeline reference.
// SAFETY: Sole definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_compile_drain(queue: &mut Queue) -> *mut Job {
    core::mem::take(queue).head
}
