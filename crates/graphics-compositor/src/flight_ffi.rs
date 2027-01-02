//! The locked compositor queue in flight.h. Device calls can inspect a
//! borrowed BO. Failure recovery runs only after the queue borrow ends.
#![allow(unsafe_code, reason = "Export the compositor flight.h ABI")]

use crate::draw_plan_ffi::MappedMixer;
use crate::flight::{self, Completions, Device, Queue};
#[cfg(feature = "comparison")]
use crate::flight::{Publication, Timing, Wait};
use crate::order::Jobs;
use crate::order_ffi::Native;
use crate::picture::Drawn;
use crate::recording::Recording;
use crate::recording_ffi;
use crate::rings::Usage;
#[cfg(feature = "comparison")]
use crate::storage::StreamBuffers;
use crate::storage::{Buffer, Foreign, UploadPool};
use crate::v3d;
#[cfg(feature = "comparison")]
use core::ffi::c_char;
use core::ffi::{CStr, c_void};

#[cfg(not(feature = "comparison"))]
// SAFETY: The adapter atomically snapshots the last IOKit diagnostic. A
// display completion may change that field even while we hold g_lock.
unsafe extern "C" {
    fn pectin_ws_last_kr(client: *const c_void) -> u32;
}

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

#[repr(C)]
pub(crate) struct Operations {
    queue: *mut Queue,
    parts: *const u32,
    now_us: unsafe extern "C" fn() -> u64,
    order: *const Native,
    drawn: *mut [Drawn; 256],
    recovery: *mut crate::submission::Recovery,
    #[cfg(not(feature = "comparison"))]
    client: *const c_void,
    #[cfg(feature = "comparison")]
    report: unsafe extern "C" fn(*const c_char, crate::runtime::Failure),
    #[cfg(feature = "comparison")]
    describe_wait: unsafe extern "C" fn(i32, *mut c_char, usize),
    #[cfg(feature = "comparison")]
    now_ns: unsafe extern "C" fn() -> u64,
}

// The command list is borrowed only for dependency checks. V3D retains
// neither the list nor the client beyond this call.
struct Backend<'a> {
    ops: &'a Operations,
    client: Client,
    next: Option<&'a v3d::Submission>,
}

impl Device for Backend<'_> {
    fn needs_wait(&self, target: &Buffer, post: bool) -> bool {
        self.next
            .is_none_or(|next| next.needs_wait(target.handle, post && !target.no_post_sync))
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
        #[cfg(feature = "comparison")]
        // SAFETY: The failed slot remains available for diagnostics. Queue
        // and recording borrows have ended before releasing pending receipts.
        unsafe {
            self.0.ops.fail(index, self.0.ops.describe_wait)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The client and failed slot stay live through the snapshot.
        // End the queue borrow before recovery can release pending receipts.
        unsafe {
            let status = pectin_ws_last_kr(self.0.client);
            let reason = (*self.0.ops.queue).wait_error(index, status);
            self.0.ops.recover(reason.text());
        }
    }
}

impl Operations {
    #[cfg(feature = "comparison")]
    /// # Safety
    /// Hold g_lock with no queue, history or recording loan. The formatter
    /// writes a NUL-terminated diagnostic and retains no pointer to it.
    unsafe fn fail<T>(&self, fault: T, describe: unsafe extern "C" fn(T, *mut c_char, usize)) {
        let mut reason = [0; 96];
        // SAFETY: Snapshot the kernel error and draw count before recovery.
        unsafe { describe(fault, reason.as_mut_ptr(), reason.len()) };
        // SAFETY: The formatter wrote a terminated message into local storage.
        unsafe { self.recover(CStr::from_ptr(reason.as_ptr())) }
    }

    /// # Safety
    /// Hold g_lock with no queue, history or recording loan. Supply a live
    /// NUL-terminated diagnostic for the duration of this call.
    pub(crate) unsafe fn recover(&self, reason: &CStr) {
        // SAFETY: Recovery holds exclusive access to disjoint globals. The
        // owners of pending AIR passes keep receipts live until publication.
        let failure = unsafe {
            recording_ffi::failed_job(&*self.order, &mut *self.drawn, &mut *self.recovery)
        };
        // SAFETY: The mutex remains held. Both loggers synchronously consume
        // the completed message after recovery has released all state borrows.
        unsafe {
            #[cfg(feature = "comparison")]
            (self.report)(reason.as_ptr(), failure);
            #[cfg(not(feature = "comparison"))]
            crate::runtime_ffi::log(failure.report(reason));
        }
    }

    /// # Safety
    /// Hold the queue lock, release state borrows and supply the backend
    /// responsible for all outstanding submissions.
    pub(crate) unsafe fn wait_all(&self, client: Client, traced: bool) {
        flight::wait_all(
            &mut Locked(Backend {
                ops: self,
                client,
                next: None,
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
                next: None,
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
    assert!(offset_of!(Operations, now_us) == 16 && offset_of!(Operations, order) == 24);
    assert!(offset_of!(Operations, drawn) == 32 && offset_of!(Operations, recovery) == 40);
    #[cfg(feature = "comparison")]
    assert!(offset_of!(Operations, report) == 48 && offset_of!(Operations, describe_wait) == 56);
    #[cfg(feature = "comparison")]
    assert!(offset_of!(Operations, now_ns) == 64 && size_of::<Operations>() == 72);
    #[cfg(not(feature = "comparison"))]
    assert!(offset_of!(Operations, client) == 48 && size_of::<Operations>() == 56);
};

#[repr(C)]
pub(crate) struct Finish<'a> {
    pub(crate) waits: &'a Operations,
    pub(crate) client: *const Client,
    sources: *const Foreign,
    synced: *mut crate::batch::SyncHistory,
    target: *const Buffer,
    twin: *const u32,
    pub(crate) mix: MappedMixer,
    #[cfg(feature = "comparison")]
    trace_picture: unsafe extern "C" fn(bool),
    uploads: *const UploadPool,
    #[cfg(feature = "comparison")]
    streams: unsafe extern "C" fn() -> StreamBuffers,
    #[cfg(not(feature = "comparison"))]
    streams: &'a crate::storage_ffi::StreamStorage,
    pub(crate) job: *mut c_void,
    pub(crate) device: *mut c_void,
    job_failed: *const bool,
    #[cfg(feature = "comparison")]
    describe_submission: unsafe extern "C" fn(flight::Fault, *mut c_char, usize),
    #[cfg(feature = "comparison")]
    trace: unsafe extern "C" fn(i32, u64, i32, u64, bool),
}

// Only the encoded list and measurements survive recording destruction.
struct Encoded {
    list: v3d::Submission,
    render_px: u64,
    load: i32,
}

struct Batch<'a> {
    ops: &'a Finish<'a>,
    order: &'a Native,
    client: Client,
}

impl flight::Commands for Batch<'_> {
    type Encoded = Encoded;

    fn remember(&self, recording: &Recording) -> bool {
        // SAFETY: Only an eligible closed clear reaches this point. Its color
        // remains initialized until destruction. The disjoint picture history
        // is exclusively held under g_lock.
        unsafe { recording.remember(&mut *self.ops.waits.drawn, &*self.order.color) }
    }

    fn trace_picture(&self, same: bool) {
        #[cfg(feature = "comparison")]
        // SAFETY: No recording or history borrow survives the comparison.
        unsafe {
            (self.ops.trace_picture)(same)
        }
        #[cfg(not(feature = "comparison"))]
        if v3d::tracing() {
            let batch = self.order.open;
            // SAFETY: The closed batch retains its initialized destination
            // and draw count until destruction. Read only these scalar fields.
            let (width, height, handle, draws) = unsafe {
                (
                    (*batch).dst.width,
                    (*batch).dst.height,
                    (*batch).dst.reference.handle,
                    (*batch).record.progress.draws,
                )
            };
            let kind = if same { 'E' } else { 'e' };
            let event = crate::runtime::report::Report::<160>::new(format_args!(
                "{kind}{width}x{height}/h{handle}/d{draws}"
            ));
            v3d::append_trace(event.text().to_bytes());
        }
    }

    fn encode(&self) -> Option<Encoded> {
        // SAFETY: The closed job remains stationary with its active slot.
        let (render_px, load) = unsafe { v3d::measure_job(self.ops.job) };
        #[cfg(feature = "comparison")]
        // SAFETY: The callback reads the current slot before command writes.
        let streams = unsafe { (self.ops.streams)() };
        #[cfg(not(feature = "comparison"))]
        // SAFETY: No queue or upload-pool borrow is live at the query.
        let streams = unsafe { self.ops.streams.buffers() };
        // SAFETY: g_lock protects the initialized pool and disjoint state.
        // No callback runs until all five buffer fields have been updated.
        let (uploads, mut jobs) = unsafe { (&*self.ops.uploads, self.order.driver()) };
        let state = jobs.state();
        let slot = state.queue.slots.current as usize;
        let open = state.open;
        let usage = Usage::new(open.progress.stream_bytes(), open.small, open.large);
        for (buffer, bytes) in uploads.writes(slot, streams, usage) {
            // SAFETY: Each present slot BO is live and exclusively writable
            // before encoding. No other field or mapped memory is borrowed.
            unsafe { (*buffer.cast::<Buffer>().as_ptr()).upload_bytes = bytes };
        }
        // SAFETY: The command mappings are exclusively writable after
        // the queue, recording and pool borrows have ended.
        let list = unsafe { v3d::end_job(self.ops.job) }?;
        Some(Encoded {
            list,
            render_px,
            load,
        })
    }

    fn destroy(&self) {
        // SAFETY: Release the recording once, without freeing slot storage.
        unsafe { v3d::destroy_job(self.ops.job) }
    }

    fn asynchronous(&self) -> bool {
        // SAFETY: The read-only query runs under g_lock with no state borrow.
        unsafe { self.order.driver() }.asynchronous()
    }

    fn dependencies(&self, job: &Encoded) -> bool {
        // Successful encoding initialized the command list. Waits can
        // recover the queue and invalidate shared passes before submission.
        flight::wait_dependencies(&mut Locked(Backend {
            ops: self.ops.waits,
            client: self.client,
            next: Some(&job.list),
        }))
    }

    fn now_us(&self) -> u64 {
        // SAFETY: Native monotonic clock, no access to compositor storage.
        unsafe { (self.ops.waits.now_us)() }
    }

    fn submit(&self, job: &Encoded) -> bool {
        // SAFETY: The backend consumes the encoded list synchronously.
        unsafe { job.list.submit_cl(self.ops.device) }
    }

    fn submit_async(&self, job: &Encoded, post: &mut bool) -> u64 {
        // SAFETY: The client owns this list's resources. The post flag is
        // initialized and writable only during this call.
        unsafe { job.list.submit_cl_async(self.client, post) }
    }

    fn failed(&self, fault: flight::Fault) {
        #[cfg(feature = "comparison")]
        // SAFETY: Diagnostics and recovery run with no outstanding state loan.
        unsafe {
            self.ops.waits.fail(fault, self.ops.describe_submission)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The closed recording still has its initialized destination
        // and draw count. Read the current backend only for an async failure.
        // Synchronous errors use the original IOKit client even if a test
        // installed a replacement backend. No borrow survives into recovery.
        unsafe {
            let waits = self.ops.waits;
            let (operation, client) = match fault {
                flight::Fault::Overflow => return waits.recover(c"job encoding overflowed"),
                flight::Fault::Synchronous => ("SUBMIT_CL", waits.client),
                flight::Fault::Asynchronous => ("SUBMIT_CL2", self.client.cast_const()),
            };
            let status = pectin_ws_last_kr(client);
            let batch = self.order.open;
            let reason = crate::runtime::report::job_error(
                operation,
                status,
                (*batch).record.progress.draws,
                (*batch).dst.width,
                (*batch).dst.height,
            );
            waits.recover(reason.text());
        }
    }

    fn publish(&self, sequence: u64) {
        // SAFETY: Native submission succeeded. Disjoint recording, target and
        // source storage are live and the passes retain their aligned receipts.
        unsafe {
            recording_ffi::publish_recording(
                self.order,
                &*self.ops.sources,
                &mut *self.ops.synced,
                (*self.ops.target).handle,
                sequence,
            )
        }
    }

    fn outputs(&self, job: &Encoded) -> flight::Outputs {
        // SAFETY: The locked target wrapper and twin handle remain initialized
        // through publication. Only the metadata is copied, never BO storage.
        let (target, twin) = unsafe { ((*self.ops.target).clone(), *self.ops.twin) };
        flight::Outputs {
            target,
            twin,
            sync_bytes: job.list.sync_bytes,
            copy_only: job.list.copy_only,
            user_sync: job.list.user_sync(),
        }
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

    fn trace(&self, job: &Encoded, slot: i32, elapsed_us: u64, big: bool) {
        assert!((0..crate::submission::SLOTS).contains(&slot));
        #[cfg(feature = "comparison")]
        // SAFETY: The locked slot still contains the completed job's fields.
        unsafe {
            (self.ops.trace)(slot, elapsed_us, job.load, job.render_px, big)
        }
        #[cfg(not(feature = "comparison"))]
        if v3d::tracing() {
            // SAFETY: The traced wait left this slot's fields intact. The
            // locked batch's blur buffer starts empty and snprintf always
            // terminates its ASCII prefix. No other batch fields are borrowed.
            let event = unsafe {
                let blur = &raw const (*self.order.open).blur;
                let blur = core::ffi::CStr::from_ptr(blur.cast());
                (&*self.ops.waits.queue).submission_trace(
                    slot as usize,
                    elapsed_us,
                    job.load,
                    job.render_px,
                    big,
                    blur,
                )
            };
            v3d::append_trace(event.text().to_bytes());
        }
    }
}

/// # Safety
/// Supply flight.h's operations under g_lock for the closed recording.
/// Lend separate picture history and the initialized color of any clear.
/// Each present stream and upload BO in the current slot permits an
/// exclusive upload_bytes write until V3D consumes those lengths. Keep the backend,
/// wrappers and slot-owned BOs live for their jobs and each shared receipt
/// until its release store. Callbacks must return synchronously and never unwind.
pub(crate) unsafe fn finish(order: &Native, ops: &Finish<'_>, discard: bool, big: bool) {
    // SAFETY: The native lock grants exclusive access between callbacks. A
    // discarded job need not provide a load action or failure flag.
    let (mut jobs, client) = unsafe { (order.driver(), *ops.client) };
    let closed = flight::Closed {
        discard,
        big,
        // SAFETY: A retained job has an initialized mf_load_action and flag.
        clear: !discard && unsafe { *order.load == 2 },
        // SAFETY: No callback has replaced the retained recording.
        failed: !discard && unsafe { *ops.job_failed },
    };
    flight::finish(&mut jobs, &Batch { ops, order, client }, closed);
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply the same locked recording and storage as finish.
// SAFETY: The mfws.c fixtures install this operation in the scripted table.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_finish_batch(
    order: &Native,
    ops: &Finish<'_>,
    discard: bool,
    big: bool,
) {
    // SAFETY: The fixture invokes this callback only for a closed job.
    unsafe { finish(order, ops, discard, big) }
}

const _: () = {
    use core::mem::offset_of;
    type Ops = Finish<'static>;
    assert!(align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, waits) == 0 && offset_of!(Ops, client) == 8);
    assert!(offset_of!(Ops, sources) == 16 && offset_of!(Ops, synced) == 24);
    assert!(offset_of!(Ops, target) == 32 && offset_of!(Ops, twin) == 40);
    assert!(offset_of!(Ops, mix) == 48);
    #[cfg(feature = "comparison")]
    {
        assert!(offset_of!(Ops, trace_picture) == 56);
        assert!(offset_of!(Ops, uploads) == 64 && offset_of!(Ops, streams) == 72);
        assert!(offset_of!(Ops, job) == 80 && offset_of!(Ops, device) == 88);
        assert!(offset_of!(Ops, job_failed) == 96);
        assert!(offset_of!(Ops, describe_submission) == 104 && offset_of!(Ops, trace) == 112);
        assert!(size_of::<Ops>() == 120);
    }
    #[cfg(not(feature = "comparison"))]
    {
        assert!(offset_of!(Ops, uploads) == 56 && offset_of!(Ops, streams) == 64);
        assert!(offset_of!(Ops, job) == 72 && offset_of!(Ops, device) == 80);
        assert!(offset_of!(Ops, job_failed) == 88 && size_of::<Ops>() == 96);
    }
};
