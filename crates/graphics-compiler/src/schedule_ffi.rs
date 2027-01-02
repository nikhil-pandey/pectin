//! Private compile queue ABI from mfcs_render.h.
#![allow(
    unsafe_code,
    reason = "Call synchronous native compiler steps and borrow the locked job queue"
)]

#[cfg(test)]
pub(crate) mod parity;

use crate::schedule::{self, Translation, Variant};
use core::ffi::c_void;
use core::mem::offset_of;
use core::ptr::null_mut;

// C allocates the job and retains its pipeline until the worker or cancelling
// thread has processed it. Rust never dereferences the payload pointers.
#[repr(C)]
pub(crate) struct Job {
    pub(crate) next: *mut Job,
    pub(crate) pipeline: *mut c_void,
    pub(crate) variant: *mut c_void,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Queue {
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
/// Hold the queue lock and lend a finite list of live jobs until return.
// SAFETY: Unique definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_compile_pending(queue: &Queue) -> u32 {
    let mut cursor = queue.head;
    let mut count = 0u32;
    while !cursor.is_null() {
        // SAFETY: All links are initialized and stable under the queue lock.
        cursor = unsafe { (*cursor).next };
        count = count.wrapping_add(1);
    }
    count
}

/// # Safety
/// Keep the pipeline locked. The synchronous callback advances the supplied
/// cursor, returning a valid state or Missing at the end. It must not retain
/// the cursor or unwind. Supply a disjoint writable status or null.
// SAFETY: Unique definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pipeline_status(
    state: Translation,
    mut cursor: *const c_void,
    next: unsafe extern "C" fn(*mut *const c_void) -> Variant,
    translated: *mut i32,
) -> u32 {
    let (status, completed) = schedule::pipeline_status(state, || {
        // SAFETY: The lock keeps all variants live for this traversal.
        unsafe { next(&mut cursor) }
    });
    if !translated.is_null() {
        // SAFETY: A non-null pointer designates one writable native int.
        unsafe { translated.write(status) };
    }
    completed
}

impl Queue {
    /// # Safety
    /// Exclusively own all linked jobs and the new zero-linked job under
    /// the queue lock. Transfer ownership until the next pop or drain.
    pub(crate) unsafe fn push(&mut self, job: *mut Job) {
        if self.tail.is_null() {
            self.head = job;
        } else {
            // SAFETY: The live tail and fresh node are distinct and exclusive.
            unsafe { (*self.tail).next = job };
        }
        self.tail = job;
    }

    /// # Safety
    /// Hold the queue lock over all linked jobs. Ownership of the removed
    /// head transfers to the caller until it releases the job reference.
    pub(crate) unsafe fn pop(&mut self) -> *mut Job {
        let job = self.head;
        if !job.is_null() {
            // SAFETY: The live head has an initialized next field under the lock.
            self.head = unsafe { (*job).next };
            if self.head.is_null() {
                self.tail = null_mut();
            }
        }
        job
    }

    pub(crate) fn drain(&mut self) -> *mut Job {
        core::mem::take(self).head
    }
}
