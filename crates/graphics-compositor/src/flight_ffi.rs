//! The locked compositor queue in flight.h. Device calls can inspect a
//! borrowed BO. Failure recovery runs only after the queue borrow ends.
#![allow(unsafe_code, reason = "Export the compositor flight.h ABI")]

use crate::flight::{self, Completions, Device, Publication, Queue, Timing, Wait};
use crate::order::Jobs;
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
pub(crate) struct Operations {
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

impl Operations {
    /// # Safety
    /// Hold g_lock and supply a slot in 0..NSUB and the backend that owns
    /// its pending sequence. Release queue and recording borrows before entry.
    pub(crate) unsafe fn wait_slot(&self, client: Client, index: i32) {
        flight::wait_slot(
            &mut Locked(Backend {
                ops: self,
                client,
                next: null(),
            }),
            index,
        );
    }
}

/// # Safety
/// Supply the locked flight.h operations, a slot in 0..NSUB and the
/// compositor backend that owns any pending sequence in that slot.
// SAFETY: Unique definition matching flight.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wait_slot(ops: &Operations, client: Client, index: i32) {
    // SAFETY: The pooled job and blur callers release state before waiting.
    unsafe { ops.wait_slot(client, index) }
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

type Context = *mut c_void;

#[repr(C)]
struct Finish<'a> {
    order: &'a crate::order_ffi::Native,
    waits: &'a Operations,
    sources: *const Foreign,
    synced: *mut crate::batch::SyncHistory,
    target: *const u32,
    remember: unsafe extern "C" fn() -> bool,
    encode: unsafe extern "C" fn(Context) -> bool,
    destroy: unsafe extern "C" fn(Context),
    submit: unsafe extern "C" fn(Submission) -> bool,
    submit_async: unsafe extern "C" fn(Client, Submission, &mut bool) -> u64,
    failed: unsafe extern "C" fn(flight::Fault),
    outputs: unsafe extern "C" fn(Context) -> flight::Outputs,
    note_write: unsafe extern "C" fn(u32, u64),
    tracing: unsafe extern "C" fn() -> bool,
    trace: unsafe extern "C" fn(Context, i32, u64),
}

// Created only by the locked entry point. The native job retains ownership
// of the command list and all borrowed BOs through publication.
struct Batch<'a> {
    ops: &'a Finish<'a>,
    context: Context,
    client: Client,
    list: Submission,
}

impl flight::Commands for Batch<'_> {
    fn remember(&self) -> bool {
        // SAFETY: Only eligible clear jobs reach the native color and hash inputs.
        unsafe { (self.ops.remember)() }
    }

    fn encode(&self) -> bool {
        // SAFETY: The native recording is live and the output list is writable.
        unsafe { (self.ops.encode)(self.context) }
    }

    fn destroy(&self) {
        // SAFETY: Release the recording once, without freeing slot storage.
        unsafe { (self.ops.destroy)(self.context) }
    }

    fn asynchronous(&self) -> bool {
        // SAFETY: The read-only query runs under g_lock with no state borrow.
        unsafe { self.ops.order.driver() }.asynchronous()
    }

    fn dependencies(&self) -> bool {
        // SAFETY: Successful encoding initialized the command list. Waits can
        // recover the queue and invalidate shared passes before submission.
        unsafe { pectin_wait_dependencies(self.ops.waits, self.client, self.list) }
    }

    fn now_us(&self) -> u64 {
        // SAFETY: Native monotonic clock, no access to compositor storage.
        unsafe { (self.ops.waits.now_us)() }
    }

    fn submit(&self) -> bool {
        // SAFETY: The backend consumes the encoded list synchronously.
        unsafe { (self.ops.submit)(self.list) }
    }

    fn submit_async(&self, post: &mut bool) -> u64 {
        // SAFETY: The client owns this list's resources. The post flag is
        // initialized and writable only during this call.
        unsafe { (self.ops.submit_async)(self.client, self.list, post) }
    }

    fn failed(&self, fault: flight::Fault) {
        // SAFETY: Diagnostics and recovery run with no outstanding state loan.
        unsafe { (self.ops.failed)(fault) }
    }

    fn publish(&self, sequence: u64) {
        // SAFETY: Native submission succeeded. Disjoint recording, target and
        // source storage are live and the passes retain their aligned receipts.
        unsafe {
            crate::recording_ffi::pectin_publish_recording(
                self.ops.order,
                &*self.ops.sources,
                &mut *self.ops.synced,
                *self.ops.target,
                sequence,
            )
        }
    }

    fn outputs(&self) -> flight::Outputs {
        // SAFETY: The native caller projects initialized fields after encoding.
        unsafe { (self.ops.outputs)(self.context) }
    }

    fn sources(&self) -> &Foreign {
        // SAFETY: The locked source wrappers remain stable through publication.
        unsafe { &*self.ops.sources }
    }

    fn note_write(&self, handle: u32, sequence: u64) {
        // SAFETY: Both scalars belong to the accepted asynchronous job.
        unsafe { (self.ops.note_write)(handle, sequence) }
    }

    fn tracing(&self) -> bool {
        // SAFETY: Read-only diagnostic query under the compositor lock.
        unsafe { (self.ops.tracing)() }
    }

    fn wait_traced(&self) {
        // SAFETY: The queue now owns the submitted job. No borrow survives
        // recovery or the traced drain.
        unsafe { pectin_wait_all(self.ops.waits, self.client, true) }
    }

    fn trace(&self, slot: i32, elapsed_us: u64) {
        assert!((0..crate::submission::SLOTS).contains(&slot));
        // SAFETY: The locked slot still contains the completed job's fields.
        unsafe { (self.ops.trace)(self.context, slot, elapsed_us) }
    }
}

/// # Safety
/// Supply flight.h's operations under g_lock for the closed recording.
/// The native context contains the writable command list. Keep the backend,
/// wrappers and slot-owned BOs live for their jobs and each shared receipt
/// until its release store. Callbacks must return synchronously and never unwind.
// SAFETY: Unique definition matching flight.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_finish_batch(
    ops: &Finish<'_>,
    context: Context,
    client: Client,
    list: Submission,
    closed: flight::Closed,
) {
    // SAFETY: The native lock grants exclusive access between callbacks.
    let mut jobs = unsafe { ops.order.driver() };
    flight::finish(
        &mut jobs,
        &Batch {
            ops,
            context,
            client,
            list,
        },
        closed,
    );
}

const _: () = {
    use core::mem::offset_of;
    type Ops = Finish<'static>;
    assert!(size_of::<Ops>() == 120 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, order) == 0 && offset_of!(Ops, waits) == 8);
    assert!(offset_of!(Ops, sources) == 16 && offset_of!(Ops, synced) == 24);
    assert!(offset_of!(Ops, target) == 32 && offset_of!(Ops, remember) == 40);
    assert!(offset_of!(Ops, encode) == 48 && offset_of!(Ops, destroy) == 56);
    assert!(offset_of!(Ops, submit) == 64 && offset_of!(Ops, submit_async) == 72);
    assert!(offset_of!(Ops, failed) == 80 && offset_of!(Ops, outputs) == 88);
    assert!(offset_of!(Ops, note_write) == 96 && offset_of!(Ops, tracing) == 104);
    assert!(offset_of!(Ops, trace) == 112);
};
