//! The locked compositor queue in flight.h. Device calls can inspect a
//! borrowed BO. Failure recovery runs only after the queue borrow ends.
#![allow(unsafe_code, reason = "Export the compositor flight.h ABI")]

use crate::flight::{self, Completions, Device, Publication, Queue, Timing, Wait};
use crate::storage::{Buffer, Foreign};
use core::ffi::c_void;
use core::ptr::null;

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

type Client = *mut c_void;
type Submission = *const c_void;

#[repr(C)]
struct Operations {
    queue: *mut Queue,
    parts: *const u32,
    needs_wait: unsafe extern "C" fn(Submission, &Buffer, bool) -> bool,
    now_us: unsafe extern "C" fn() -> u64,
    wait: unsafe extern "C" fn(Client, u64) -> bool,
    now_ns: unsafe extern "C" fn() -> u64,
    latency: unsafe extern "C" fn(u64),
    record_sync: unsafe extern "C" fn(u64, u64, u64, u32, u32),
    sync: unsafe extern "C" fn(Client, &Buffer) -> bool,
    failed: unsafe extern "C" fn(i32),
}

// The command list is borrowed only for dependency checks. Neither it nor
// the IOKit client is projected into Rust or retained beyond this call.
struct Backend<'a> {
    ops: &'a Operations,
    client: Client,
    next: Submission,
}

impl Device for Backend<'_> {
    fn needs_wait(&self, target: &Buffer, post: bool) -> bool {
        self.next.is_null()
            // SAFETY: mf_render_needs_wait reads only the initialized command
            // fields and the pending slot's immutable destination wrapper.
            || unsafe { (self.ops.needs_wait)(self.next, target, post) }
    }

    fn now_us(&self) -> u64 {
        // SAFETY: Monotonic clock with no access to the locked queue.
        unsafe { (self.ops.now_us)() }
    }

    fn wait(&self, sequence: u64) -> bool {
        // SAFETY: The pending job belongs to this live IOKit client.
        unsafe { (self.ops.wait)(self.client, sequence) }
    }

    fn now_ns(&self) -> u64 {
        // SAFETY: Same synchronous clock as at publication.
        unsafe { (self.ops.now_ns)() }
    }

    fn latency(&self, ns: u64) {
        // SAFETY: Synchronous performance counter accepting a scalar.
        unsafe { (self.ops.latency)(ns) }
    }

    fn skipped(&self, bytes: u32) {
        // SAFETY: mf_perf_record_sync accepts a skipped BO's size and count.
        unsafe { (self.ops.record_sync)(0, 0, u64::from(bytes), 0, 1) }
    }

    fn sync(&self, target: &Buffer) -> bool {
        // SAFETY: The client owns this BO through post-sync. The callback
        // reads the wrapper synchronously after a successful sequence wait.
        unsafe { (self.ops.sync)(self.client, target) }
    }
}

struct Locked<'a>(Backend<'a>);

impl Completions for Locked<'_> {
    fn state(&mut self) -> (&mut Queue, &impl Device) {
        // SAFETY: g_lock protects the initialized queue. The exclusive loan
        // prevents failed() from reentering until all slot borrows end.
        (unsafe { &mut *self.0.ops.queue }, &self.0)
    }

    fn parts(&self) -> u32 {
        // SAFETY: Read the locked open recording afresh after any recovery.
        unsafe { *self.0.ops.parts }
    }

    fn failed(&mut self, index: i32) {
        assert!((0..crate::submission::SLOTS).contains(&index));
        // SAFETY: The failed slot remains available for diagnostics. The
        // callback can update the queue and release pending receipts.
        unsafe { (self.0.ops.failed)(index) }
    }
}

/// # Safety
/// Supply the locked flight.h operations, a slot in 0..NSUB and the
/// compositor backend that owns any pending sequence in that slot.
// SAFETY: Unique definition matching flight.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wait_slot(ops: &Operations, client: Client, index: i32) {
    flight::wait_slot(
        &mut Locked(Backend {
            ops,
            client,
            next: null(),
        }),
        index,
    );
}

/// # Safety
/// Supply the locked flight.h operations and the backend that owns all
/// pending jobs. For tracing, the last-submitted index names the new job.
// SAFETY: Unique definition matching flight.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wait_all(ops: &Operations, client: Client, traced: bool) {
    flight::wait_all(
        &mut Locked(Backend {
            ops,
            client,
            next: null(),
        }),
        traced,
    );
}

/// # Safety
/// Supply the locked flight.h operations, the live asynchronous client and
/// a separate, immutable command list with its BO handle prefix initialized.
// SAFETY: Unique definition matching flight.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wait_dependencies(
    ops: &Operations,
    client: Client,
    next: Submission,
) -> bool {
    flight::wait_dependencies(&mut Locked(Backend { ops, client, next }))
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Operations>() == 80 && align_of::<Operations>() == 8);
    assert!(offset_of!(Operations, queue) == 0 && offset_of!(Operations, parts) == 8);
    assert!(offset_of!(Operations, needs_wait) == 16 && offset_of!(Operations, now_us) == 24);
    assert!(offset_of!(Operations, wait) == 32 && offset_of!(Operations, now_ns) == 40);
    assert!(offset_of!(Operations, latency) == 48 && offset_of!(Operations, record_sync) == 56);
    assert!(offset_of!(Operations, sync) == 64 && offset_of!(Operations, failed) == 72);
};
