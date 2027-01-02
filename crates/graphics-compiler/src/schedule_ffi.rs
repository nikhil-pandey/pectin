//! The compiler queue uses the process-wide pthread mutex and condition
//! variable initialized by the native compiler. Each worker pop transfers
//! one retained pipeline and any queued variant to the receiving thread.
#![allow(unsafe_code, reason = "pthread queue lock and intrusive job ownership")]

#[cfg(test)]
pub(crate) mod parity;

use crate::compiler_ffi::{calloc, free, startup};
use core::ffi::{c_int, c_void};
use core::ptr::null_mut;

// SAFETY: compiler_abi.c checks both pthread types against the SDK and
// initializes this stationary mutex and condition before the first job.
unsafe extern "C" {
    static mut pectin_background_lock: crate::render_ffi::Mutex;
    static mut pectin_background_condition: crate::render_ffi::Condition;
    fn pthread_cond_wait(condition: *mut c_void, mutex: *mut c_void) -> c_int;
    fn pthread_cond_signal(condition: *mut c_void) -> c_int;
}

pub(crate) struct Job {
    pub(crate) next: *mut Job,
    pub(crate) pipeline: *mut c_void,
    pub(crate) variant: *mut c_void,
}

impl Job {
    /// # Safety
    /// Keep the pipeline live through scheduling. Only accepted jobs
    /// acquire their own reference. Release a rejected node immediately.
    pub(crate) unsafe fn allocate(pipeline: *mut c_void) -> *mut Self {
        // SAFETY: The allocation owns an aligned, zero-linked record.
        // The caller initializes any variant before publishing to the queue.
        unsafe {
            let job = calloc(1, size_of::<Self>()).cast::<Self>();
            if !job.is_null() {
                (*job).pipeline = pipeline;
            }
            job
        }
    }
}

#[derive(Default)]
struct Queue {
    head: *mut Job,
    tail: *mut Job,
}

/// # Safety
/// Hold the queue lock and lend a finite list of live jobs until return.
unsafe fn pending(queue: &Queue) -> u32 {
    let mut cursor = queue.head;
    let mut count = 0u32;
    while !cursor.is_null() {
        // SAFETY: All links are initialized and stable under the queue lock.
        cursor = unsafe { (*cursor).next };
        count = count.wrapping_add(1);
    }
    count
}

impl Queue {
    /// # Safety
    /// Exclusively own all linked jobs and the new zero-linked job under
    /// the queue lock. Transfer ownership until the next pop or drain.
    unsafe fn push(&mut self, job: *mut Job) {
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
    unsafe fn pop(&mut self) -> *mut Job {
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

    fn drain(&mut self) -> *mut Job {
        core::mem::take(self).head
    }
}

struct Background {
    queue: Queue,
    threads: u32,
    idle: u32,
}

// Only Locked::state can borrow the list and counts. No borrow survives
// unlocking, including the temporary unlock inside pthread_cond_wait.
static mut BACKGROUND: Background = Background {
    queue: Queue {
        head: null_mut(),
        tail: null_mut(),
    },
    threads: 0,
    idle: 0,
};

pub(crate) struct Locked {
    mutex: *mut c_void,
    condition: *mut c_void,
}

impl Locked {
    pub(crate) fn acquire() -> Self {
        let mutex = (&raw mut pectin_background_lock).cast();
        let condition = (&raw mut pectin_background_condition).cast();
        // SAFETY: Every access to BACKGROUND uses this one initialized
        // process-wide mutex. No caller already owns the queue lock.
        unsafe { startup::pthread_mutex_lock(mutex) };
        Self { mutex, condition }
    }

    fn state(&mut self) -> &mut Background {
        let state = &raw mut BACKGROUND;
        // SAFETY: Every access holds this mutex. The exclusive guard
        // borrow ends before a wait can hand the mutex to another thread.
        unsafe { &mut *state }
    }

    pub(crate) fn pending(&mut self) -> u32 {
        // SAFETY: The mutex keeps every node and successor alive.
        unsafe { pending(&self.state().queue) }
    }

    pub(crate) fn threads(&mut self) -> u32 {
        self.state().threads
    }

    pub(crate) fn drain(&mut self) -> *mut Job {
        self.state().queue.drain()
    }

    /// # Safety
    /// Transfer an exclusive new job holding its pipeline reference.
    /// Assignment may start a worker, which must acquire the mutex before
    /// touching the queue. Never unlock during the assignment.
    pub(crate) unsafe fn publish(
        &mut self,
        job: *mut Job,
        assign: impl FnOnce(&mut u32, u32) -> bool,
    ) -> bool {
        let state = self.state();
        // SAFETY: The retained job is disjoint from all linked nodes.
        unsafe { state.queue.push(job) };
        let none = assign(&mut state.threads, state.idle);
        // SAFETY: Signal under the mutex even after a failed worker start.
        unsafe { pthread_cond_signal(self.condition) };
        none
    }

    /// Wait until ownership of one queued job can be detached. Release
    /// the queue mutex before freeing the node or taking a pipeline lock.
    pub(crate) fn receive(mut self) -> (*mut c_void, *mut c_void) {
        let node = loop {
            // SAFETY: The guard protects the list and any linked nodes.
            let node = unsafe { self.state().queue.pop() };
            if !node.is_null() {
                break node;
            }
            let state = self.state();
            state.idle = state.idle.wrapping_add(1);
            // SAFETY: No borrow of the list or counts survives this release
            // and reacquisition. Spurious wakeups retry the pop.
            unsafe { pthread_cond_wait(self.condition, self.mutex) };
            let state = self.state();
            state.idle = state.idle.wrapping_sub(1);
        };
        drop(self);
        // SAFETY: Pop transferred this node to the worker. The pipeline
        // reference and variant outlive the job allocation.
        unsafe {
            let inputs = ((*node).pipeline, (*node).variant);
            free(node.cast());
            inputs
        }
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        // SAFETY: This non-Send guard owns the queue lock on this thread.
        unsafe { startup::pthread_mutex_unlock(self.mutex) };
    }
}
