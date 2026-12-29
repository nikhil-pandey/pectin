//! The locked compositor queue in flight.h. Device calls can inspect a
//! borrowed BO. Failure recovery runs only after the queue borrow ends.
#![allow(unsafe_code, reason = "Export the compositor flight.h ABI")]

use crate::flight::{self, Completions, Device, Queue};
#[cfg(feature = "comparison")]
use crate::flight::{Publication, Timing, Wait};
use crate::order::Jobs;
use crate::picture::Drawn;
use crate::recording::Recording;
use crate::recording_ffi::{self, Mixer};
use crate::storage::{Buffer, Foreign, StreamBuffers, UploadPool};
use crate::v3d;
use core::ffi::c_void;
use core::ptr::null;

#[cfg(feature = "comparison")]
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

#[cfg(feature = "comparison")]
/// # Safety
/// Lend the initialized queue exclusively for a slot in 0..NSUB, holding
/// g_lock through the subsequent native wait and any required cache sync.
// SAFETY: Unique definition matching flight.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_start_wait(queue: &mut Queue, index: i32) -> Wait {
    queue.start_wait(index)
}

#[cfg(feature = "comparison")]
/// # Safety
/// Lend the initialized queue with a valid last-submitted slot under g_lock.
// SAFETY: Unique definition matching flight.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_latest_submission(queue: &Queue, dead: bool, held: bool) -> u64 {
    queue.latest(dead, held)
}

#[cfg(feature = "comparison")]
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
    now_us: unsafe extern "C" fn() -> u64,
    #[cfg(feature = "comparison")]
    now_ns: unsafe extern "C" fn() -> u64,
    failed: unsafe extern "C" fn(i32),
}

// The command list is borrowed only for dependency checks. V3D retains
// neither the list nor the client beyond this call.
struct Backend<'a> {
    ops: &'a Operations,
    client: Client,
    next: Submission,
}

impl Device for Backend<'_> {
    fn needs_wait(&self, target: &Buffer, post: bool) -> bool {
        self.next.is_null()
            // SAFETY: Successful encoding leaves a complete list, borrowed
            // only while the pending destination is checked.
            || unsafe { v3d::needs_wait(self.next, target.handle, post && !target.no_post_sync) }
    }

    fn now_us(&self) -> u64 {
        // SAFETY: Monotonic clock with no access to the locked queue.
        unsafe { (self.ops.now_us)() }
    }

    fn wait(&self, sequence: u64) -> bool {
        // SAFETY: The pending job belongs to this live IOKit client.
        unsafe { v3d::wait_seqno(self.client, sequence) }
    }

    fn now_ns(&self) -> u64 {
        #[cfg(feature = "comparison")]
        // SAFETY: The host clock is valid while running the comparison.
        unsafe {
            (self.ops.now_ns)()
        }
        #[cfg(not(feature = "comparison"))]
        v3d::now_ns()
    }

    fn latency(&self, ns: u64) {
        v3d::record_latency(ns)
    }

    fn skipped(&self, bytes: u32) {
        v3d::record_sync(0, 0, u64::from(bytes), 0, 1)
    }

    fn sync(&self, target: &Buffer) -> bool {
        // SAFETY: The client owns the BO through post-sync after a successful wait.
        unsafe { v3d::cache_sync(self.client, target.handle, target.size) }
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
    /// Hold the queue lock, release state borrows and supply the backend
    /// responsible for all outstanding submissions.
    pub(crate) unsafe fn wait_all(&self, client: Client, traced: bool) {
        flight::wait_all(
            &mut Locked(Backend {
                ops: self,
                client,
                next: null(),
            }),
            traced,
        );
    }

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

#[cfg(feature = "comparison")]
/// # Safety
/// Supply the locked flight.h operations, a slot in 0..NSUB and the
/// compositor backend that owns any pending sequence in that slot.
// SAFETY: Unique definition matching flight.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wait_slot(ops: &Operations, client: Client, index: i32) {
    // SAFETY: The pooled job and blur callers release state before waiting.
    unsafe { ops.wait_slot(client, index) }
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply the locked flight.h operations and the backend that owns all
/// pending jobs. For tracing, the last-submitted index names the new job.
// SAFETY: Unique definition matching flight.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wait_all(ops: &Operations, client: Client, traced: bool) {
    // SAFETY: The caller supplies the locked queue and its live backend.
    unsafe { ops.wait_all(client, traced) }
}

const _: () = {
    use core::mem::offset_of;
    assert!(align_of::<Operations>() == 8);
    assert!(offset_of!(Operations, queue) == 0 && offset_of!(Operations, parts) == 8);
    assert!(offset_of!(Operations, now_us) == 16);
    #[cfg(feature = "comparison")]
    {
        assert!(offset_of!(Operations, now_ns) == 24 && offset_of!(Operations, failed) == 32);
        assert!(size_of::<Operations>() == 40);
    }
    #[cfg(not(feature = "comparison"))]
    assert!(offset_of!(Operations, failed) == 24 && size_of::<Operations>() == 32);
};

type Context = *mut c_void;

#[repr(C)]
struct Finish<'a> {
    order: &'a crate::order_ffi::Native,
    waits: &'a Operations,
    sources: *const Foreign,
    synced: *mut crate::batch::SyncHistory,
    target: *const u32,
    drawn: *mut [Drawn; 256],
    mix: Mixer,
    trace_picture: unsafe extern "C" fn(bool),
    uploads: *const UploadPool,
    measure: unsafe extern "C" fn(Context) -> StreamBuffers,
    job: *mut c_void,
    device: *mut c_void,
    failed: unsafe extern "C" fn(flight::Fault),
    outputs: unsafe extern "C" fn(Context) -> flight::Outputs,
    trace: unsafe extern "C" fn(Context, i32, u64),
}

// Created only by the locked entry point. The native job retains ownership
// of the command list and all borrowed BOs through publication.
struct Batch<'a> {
    ops: &'a Finish<'a>,
    context: Context,
    client: Client,
    list: *mut c_void,
}

impl flight::Commands for Batch<'_> {
    fn remember(&self, recording: &Recording) -> bool {
        // SAFETY: Only an eligible closed clear reaches this point. Its color
        // remains initialized until destruction. The history is disjoint and
        // the native mixer only reads the supplied words under g_lock.
        unsafe {
            recording_ffi::remember_picture(
                recording,
                &mut *self.ops.drawn,
                &*self.ops.order.color,
                self.ops.mix,
            )
        }
    }

    fn trace_picture(&self, same: bool) {
        // SAFETY: No recording or history borrow survives the comparison.
        unsafe { (self.ops.trace_picture)(same) }
    }

    fn encode(&self) -> bool {
        // SAFETY: The closed job is live. Measurement returns its current
        // slot's streams and saves the native job counters for tracing.
        let streams = unsafe { (self.ops.measure)(self.context) };
        // SAFETY: g_lock protects the initialized pool and disjoint state.
        // No callback runs until all five buffer fields have been updated.
        let (uploads, mut jobs) = unsafe { (&*self.ops.uploads, self.ops.order.driver()) };
        let state = jobs.state();
        let slot = state.queue.slots.current as usize;
        for (buffer, bytes) in uploads.writes(slot, streams, state.open) {
            // SAFETY: Each present slot BO is live and exclusively writable
            // before encoding. No other field or mapped memory is borrowed.
            unsafe { (*buffer.cast::<Buffer>().as_ptr()).upload_bytes = bytes };
        }
        // SAFETY: mf_job_end receives the native job and writable command
        // list after the queue, recording and pool borrows have ended.
        unsafe { v3d::end_job(self.ops.job, self.list) }
    }

    fn destroy(&self) {
        // SAFETY: Release the recording once, without freeing slot storage.
        unsafe { v3d::destroy_job(self.ops.job) }
    }

    fn asynchronous(&self) -> bool {
        // SAFETY: The read-only query runs under g_lock with no state borrow.
        unsafe { self.ops.order.driver() }.asynchronous()
    }

    fn dependencies(&self) -> bool {
        // Successful encoding initialized the command list. Waits can
        // recover the queue and invalidate shared passes before submission.
        flight::wait_dependencies(&mut Locked(Backend {
            ops: self.ops.waits,
            client: self.client,
            next: self.list,
        }))
    }

    fn now_us(&self) -> u64 {
        // SAFETY: Native monotonic clock, no access to compositor storage.
        unsafe { (self.ops.waits.now_us)() }
    }

    fn submit(&self) -> bool {
        // SAFETY: The backend consumes the encoded list synchronously.
        unsafe { v3d::submit_cl(self.ops.device, self.list) }
    }

    fn submit_async(&self, post: &mut bool) -> u64 {
        // SAFETY: The client owns this list's resources. The post flag is
        // initialized and writable only during this call.
        unsafe { v3d::submit_cl_async(self.client, self.list, post) }
    }

    fn failed(&self, fault: flight::Fault) {
        // SAFETY: Diagnostics and recovery run with no outstanding state loan.
        unsafe { (self.ops.failed)(fault) }
    }

    fn publish(&self, sequence: u64) {
        // SAFETY: Native submission succeeded. Disjoint recording, target and
        // source storage are live and the passes retain their aligned receipts.
        unsafe {
            recording_ffi::publish_recording(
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
        v3d::note_write(handle, sequence)
    }

    fn tracing(&self) -> bool {
        v3d::tracing()
    }

    fn wait_traced(&self) {
        // SAFETY: The queue now owns the submitted job. No borrow survives
        // recovery or the traced drain.
        unsafe { self.ops.waits.wait_all(self.client, true) }
    }

    fn trace(&self, slot: i32, elapsed_us: u64) {
        assert!((0..crate::submission::SLOTS).contains(&slot));
        // SAFETY: The locked slot still contains the completed job's fields.
        unsafe { (self.ops.trace)(self.context, slot, elapsed_us) }
    }
}

/// # Safety
/// Supply flight.h's operations under g_lock for the closed recording.
/// Lend separate picture history and the initialized color of any clear.
/// Each present stream and upload BO in the current slot permits an
/// exclusive upload_bytes write until mf_job_end consumes those lengths.
/// The native context contains the writable command list. Keep the backend,
/// wrappers and slot-owned BOs live for their jobs and each shared receipt
/// until its release store. Callbacks must return synchronously and never unwind.
// SAFETY: Unique definition matching flight.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_finish_batch(
    ops: &Finish<'_>,
    context: Context,
    client: Client,
    list: *mut c_void,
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
    assert!(offset_of!(Ops, target) == 32 && offset_of!(Ops, drawn) == 40);
    assert!(offset_of!(Ops, mix) == 48 && offset_of!(Ops, trace_picture) == 56);
    assert!(offset_of!(Ops, uploads) == 64 && offset_of!(Ops, measure) == 72);
    assert!(offset_of!(Ops, job) == 80 && offset_of!(Ops, device) == 88);
    assert!(offset_of!(Ops, failed) == 96 && offset_of!(Ops, outputs) == 104);
    assert!(offset_of!(Ops, trace) == 112);
};
