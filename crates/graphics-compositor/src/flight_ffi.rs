//! The locked compositor queue in flight.h. Waits and device operations
//! happen after each borrow ends. No pointer in an mf_bo is dereferenced.
#![allow(unsafe_code, reason = "Export the compositor flight.h ABI")]

use crate::flight::{Publication, Queue, Timing, Wait};
use crate::storage::{Buffer, Foreign};

/// # Safety
/// Exclusively lend a zero-initialized or previously updated queue with valid
/// indices and a free current slot. Lend live, initialized source wrappers
/// separately. Retain the target BO through the wait and any post-sync.
// SAFETY: Unique definition matching flight.h and the checked mf_bo layout.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_publish_submission(
    queue: &mut Queue,
    target: Buffer,
    sources: &Foreign,
    job: Publication,
) -> i32 {
    queue.publish(target, sources, job)
}

/// # Safety
/// Lend the initialized queue exclusively for a slot in 0..NSUB, holding
/// g_lock through the subsequent native wait and any required cache sync.
// SAFETY: Unique definition matching flight.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_start_wait(queue: &mut Queue, index: i32) -> Wait {
    queue.start_wait(index)
}

/// # Safety
/// Lend the initialized queue with a valid last-submitted slot under g_lock.
// SAFETY: Unique definition matching flight.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_latest_submission(queue: &Queue, dead: bool, held: bool) -> u64 {
    queue.latest(dead, held)
}

// SAFETY: Unique by-value definition matching flight.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_job_time(timing: Timing, start: u64, end: u64, waiting: bool) -> Timing {
    timing.elapsed(start, end, waiting)
}
