//! Submission, completion and continuation under the compiler lock.
//! Native state remains opaque. Each projection observes the current pass
//! after all earlier waits, preparation, copies and publication callbacks.

use super::{Pass, pending, read_visibility};
use crate::pass::{
    self,
    targets::{self, Aspect, Color},
};
use crate::render::draw::trace;
use crate::resources::{self, Binding, FinishStep, Job, Step};
use crate::shadow_ffi::{CopyOps, storage::Mip};
use core::cell::Cell;
use core::ffi::{c_char, c_void};
use core::mem::offset_of;
use pectin_graphics_layout::transfer::Buffer;
use pectin_graphics_v3d::compiler as v3d;
use std::io::Write;

#[repr(C)]
struct Share {
    surface: *const c_void,
    writes_memory: bool,
    failed: bool,
    #[cfg(feature = "comparison")]
    callback: bool,
}

#[repr(C)]
struct Queue {
    job: Job,
    ticket: bool,
    queued_compute: bool,
    output: *const pending::Output,
    target: *const pectin_graphics_layout::transfer::Buffer,
}

#[repr(C)]
struct Recording {
    pass: *mut c_void,
    job: *mut c_void,
    commands: *mut c_void,
    gpu_us: *mut u64,
    output: *mut u64,
    draws_done: *mut u32,
    receipt: *mut u64,
    shared: *mut bool,
    draws: *mut u32,
    reason: u32,
    post: *mut bool,
    width: u32,
    height: u32,
    target: *const *mut pectin_graphics_layout::transfer::Buffer,
    buffers: *mut u32,
    job_buffers: *const u32,
    jobs: *const u32,
    error: *mut c_char,
    size: usize,
}

#[repr(C)]
struct Preserve {
    plan: Pass,
    count: u32,
    colors: *mut [Color; 8],
    next: *mut [Aspect; 2],
    scratch: *mut [*mut c_void; 2],
}

#[repr(C)]
struct Colors {
    job: Job,
    root: bool,
    failed: bool,
    targets: *const [Color; 8],
    sid: u32,
}

#[repr(C)]
struct Depth {
    aspects: *const [Aspect; 2],
    scratch: *const [*mut c_void; 2],
}

#[repr(C)]
struct Visibility {
    modes: *const u8,
    buffers: *const [*mut Buffer; pass::MAX_COUNTERS / pass::COUNTERS],
    results: *mut u8,
    add: bool,
}

#[repr(C)]
pub(super) struct Ops {
    prepare: unsafe extern "C" fn(*mut c_void),
    #[cfg(feature = "comparison")]
    submit: unsafe extern "C" fn(*mut c_void, Step) -> bool,
    #[cfg(not(feature = "comparison"))]
    submit: unsafe extern "C" fn(*mut c_void),
    copies: CopyOps,
    share: unsafe extern "C" fn(*mut c_void) -> Share,
    queue: unsafe extern "C" fn(*mut c_void) -> Queue,
    pending: &'static pending::Ops,
    recording: unsafe extern "C" fn(*mut c_void) -> Recording,
    publish: unsafe extern "C" fn(*mut c_void),
    preserve: unsafe extern "C" fn(*mut c_void) -> Preserve,
    targets: unsafe extern "C" fn(*mut c_void) -> super::start::Targets,
    colors: unsafe extern "C" fn(*mut c_void) -> Colors,
    mip: unsafe extern "C" fn(*mut c_void, u32) -> Mip,
    depth: unsafe extern "C" fn(*mut c_void) -> Depth,
    visibility: unsafe extern "C" fn(*mut c_void) -> Visibility,
    fail_ticket: Option<unsafe extern "C" fn(*mut c_void)>,
    last_us: unsafe extern "C" fn() -> u64,
    last_status: unsafe extern "C" fn() -> u32,
    log: unsafe extern "C" fn(*const c_char, ...),
}

const _: () = {
    assert!(size_of::<Share>() == 16 && align_of::<Share>() == 8);
    assert!(offset_of!(Share, surface) == 0 && offset_of!(Share, writes_memory) == 8);
    assert!(offset_of!(Share, failed) == 9);
    #[cfg(feature = "comparison")]
    assert!(offset_of!(Share, callback) == 10);
    assert!(size_of::<Queue>() == 40 && align_of::<Queue>() == 8);
    assert!(offset_of!(Queue, job) == 0 && offset_of!(Queue, ticket) == 20);
    assert!(offset_of!(Queue, queued_compute) == 21 && offset_of!(Queue, output) == 24);
    assert!(offset_of!(Queue, target) == 32);
    assert!(size_of::<Recording>() == 144 && align_of::<Recording>() == 8);
    assert!(offset_of!(Recording, pass) == 0 && offset_of!(Recording, job) == 8);
    assert!(offset_of!(Recording, commands) == 16 && offset_of!(Recording, gpu_us) == 24);
    assert!(offset_of!(Recording, output) == 32 && offset_of!(Recording, draws_done) == 40);
    assert!(offset_of!(Recording, receipt) == 48 && offset_of!(Recording, shared) == 56);
    assert!(offset_of!(Recording, draws) == 64 && offset_of!(Recording, reason) == 72);
    assert!(offset_of!(Recording, post) == 80 && offset_of!(Recording, width) == 88);
    assert!(offset_of!(Recording, height) == 92 && offset_of!(Recording, target) == 96);
    assert!(offset_of!(Recording, buffers) == 104 && offset_of!(Recording, job_buffers) == 112);
    assert!(offset_of!(Recording, jobs) == 120 && offset_of!(Recording, error) == 128);
    assert!(offset_of!(Recording, size) == 136);
    assert!(size_of::<Preserve>() == 56 && align_of::<Preserve>() == 8);
    assert!(offset_of!(Preserve, scratch) == 48 && offset_of!(Preserve, count) == 24);
    assert!(offset_of!(Preserve, colors) == 32 && offset_of!(Preserve, next) == 40);
    assert!(
        size_of::<Colors>() == 40
            && align_of::<Colors>() == 8
            && offset_of!(Colors, root) == 20
            && offset_of!(Colors, targets) == 24
            && offset_of!(Colors, sid) == 32
    );
    assert!(size_of::<Depth>() == 16 && align_of::<Depth>() == 8);
    assert!(offset_of!(Depth, aspects) == 0 && offset_of!(Depth, scratch) == 8);
    assert!(size_of::<Visibility>() == 32 && align_of::<Visibility>() == 8);
    assert!(offset_of!(Visibility, modes) == 0 && offset_of!(Visibility, buffers) == 8);
    assert!(offset_of!(Visibility, results) == 16 && offset_of!(Visibility, add) == 24);
    assert!(size_of::<Ops>() == 152 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, prepare) == 0 && offset_of!(Ops, submit) == 8);
    assert!(offset_of!(Ops, copies) == 16);
    assert!(offset_of!(Ops, share) == 32 && offset_of!(Ops, queue) == 40);
    assert!(offset_of!(Ops, pending) == 48 && offset_of!(Ops, recording) == 56);
    assert!(offset_of!(Ops, publish) == 64 && offset_of!(Ops, preserve) == 72);
    assert!(offset_of!(Ops, targets) == 80);
    assert!(offset_of!(Ops, colors) == 88 && offset_of!(Ops, mip) == 96);
    assert!(offset_of!(Ops, depth) == 104);
    assert!(offset_of!(Ops, visibility) == 112);
    assert!(offset_of!(Ops, fail_ticket) == 120 && offset_of!(Ops, last_us) == 128);
    assert!(offset_of!(Ops, last_status) == 136 && offset_of!(Ops, log) == 144);
};

enum Failure {
    Scratch,
    Restart(u32),
    Encoding,
    Submission,
    Visibility,
}

pub(super) struct Native<'a> {
    context: *mut c_void,
    ops: &'a Ops,
    pending: pending::Pending<'a>,
    pass: pending::Pass<'a>,
    recording: Recording,
    start: Cell<u64>,
}

impl<'a> Native<'a> {
    /// # Safety
    /// All operations require a live locked completion context satisfying
    /// mfcs_pass.h and mfcs_shadow.h. Keep the pass, any split preparation,
    /// and the final root alive through every synchronous, non-unwinding call.
    /// Exclusively lend the stationary recording, command lists, disjoint
    /// submission, diagnostic and timing outputs. Hold all GPU references through
    /// completion. Only a finished split may destroy the current job.
    pub(super) unsafe fn new(context: *mut c_void, ops: &'a Ops) -> Self {
        // SAFETY: The recording pass outlives each wait on earlier jobs.
        let pending = unsafe { pending::Pending::locked(ops.pending) };
        // SAFETY: The native context owns this recording throughout completion.
        let recording = unsafe { (ops.recording)(context) };
        // SAFETY: The recording pass is distinct from every earlier job.
        let pass = unsafe { pending.recording(recording.pass) };
        Self {
            context,
            ops,
            pending,
            pass,
            recording,
            start: Cell::new(0),
        }
    }

    pub(super) fn split(&self, prepare: bool) -> bool {
        resources::split(prepare, |step| self.step(step))
    }

    fn report(&self, failure: Failure) -> bool {
        use crate::compiler_ffi::snprintf;
        let r = &self.recording;
        // SAFETY: The caller retains the disjoint output through completion.
        // Encoding failures have saved a buffer count. Only a failed submit
        // samples the backend status. Both values are C unsigned ints.
        unsafe {
            match failure {
                Failure::Scratch => snprintf(
                    r.error,
                    r.size,
                    c"out of GPU memory for depth/stencil between jobs (%ux%u)".as_ptr(),
                    r.width,
                    r.height,
                ),
                Failure::Restart(count) => snprintf(
                    r.error,
                    r.size,
                    c"render job set-up failed (%ux%u, %u targets)".as_ptr(),
                    r.width,
                    r.height,
                    count,
                ),
                Failure::Encoding => snprintf(
                    r.error,
                    r.size,
                    c"render job encoding failed (%u BOs)".as_ptr(),
                    *r.buffers,
                ),
                Failure::Submission => snprintf(
                    r.error,
                    r.size,
                    c"render job submit failed (kr 0x%x)".as_ptr(),
                    (self.ops.last_status)(),
                ),
                Failure::Visibility => snprintf(
                    r.error,
                    r.size,
                    c"visibility results could not be read back".as_ptr(),
                ),
            };
        }
        false
    }

    fn queued(&self) -> bool {
        // SAFETY: Both fields belong to the locked pass and are read only
        // after submission. A shared pass may still have a zero receipt.
        unsafe { *self.recording.shared || *self.recording.receipt != 0 }
    }

    fn add_gpu_time(&self) {
        // SAFETY: The compiler lock keeps the IOKit backend stable.
        let us = unsafe { (self.ops.last_us)() };
        let total = self.recording.gpu_us;
        // SAFETY: No other thread updates this locked pass's accumulated time.
        unsafe { total.write(total.read().wrapping_add(us)) };
    }

    fn record(&self, step: FinishStep) {
        let ns = v3d::now_ns().wrapping_sub(self.start.get());
        let r = &self.recording;
        let split = matches!(step, FinishStep::RecordSplit);
        let pending = if !split && self.queued() {
            self.pending.count()
        } else {
            0
        };
        let job = if matches!(step, FinishStep::RecordFailure) {
            core::ptr::null()
        } else {
            r.job.cast_const()
        };
        // SAFETY: Until retirement or restart the job keeps both command
        // list metadata and the pending pass's first target live.
        unsafe { v3d::record_render_pass(ns, job, r.reason, pending) };
        if split {
            self.add_gpu_time();
            // SAFETY: PreserveTargets saved the draw count before preparation.
            // The prior jobs' total is a separate, exclusive pass field.
            unsafe {
                r.draws_done
                    .write(r.draws_done.read().wrapping_add(*r.draws))
            };
        } else if v3d::tracing() {
            // SAFETY: The pass and first target slot remain live until
            // publication is complete, including on a failed submission.
            let bo = unsafe { *r.target };
            if bo.is_null() {
                return;
            }
            // SAFETY: Only the completed draw count and retained BO handle
            // are needed on failure. The prior splits use unsigned addition.
            let (draws, handle) = unsafe {
                (
                    (*r.draws_done).wrapping_add(v3d::job_draw_count(r.job)),
                    (*bo).handle,
                )
            };
            trace(|dst| {
                write!(
                    dst,
                    "P{}x{}/h{handle}/d{draws}:{}",
                    r.width,
                    r.height,
                    ns / 1000
                )
            });
            if !job.is_null() {
                // SAFETY: Only a successfully completed job supplies its
                // final clip union and emitted supertile counts.
                let ([x0, y0, x1, y1], (load, emitted, grid)) =
                    unsafe { (v3d::job_bounds(job), v3d::job_tiles(job)) };
                trace(|dst| write!(dst, "R{load}/b{x0},{y0},{x1},{y1}/s{emitted},{grid}"));
            }
        }
    }

    pub(super) fn copy(&self) -> bool {
        // SAFETY: The caller lends the current copied cursor exclusively.
        // Only older passes can retire while this pass's slots are pinned.
        unsafe {
            let r = &self.recording;
            let shadows = (self.ops.pending.storage.shadows)(r.pass);
            shadows.copy(r.pass, &self.ops.copies, self.pending, r.error, r.size)
        }
    }

    fn preserve(&self) -> bool {
        // SAFETY: The pass lends disjoint, initialized target arrays. Only
        // passes with depth or stencil supply a non-null next pair.
        let state = unsafe { (self.ops.preserve)(self.context) };
        // SAFETY: The next pair is exclusive through scratch allocation.
        if let Some(next) = unsafe { state.next.as_mut() } {
            let mut intermediate = [Aspect::default(); 2];
            let ok =
                state
                    .plan
                    .preserve_aspects(next, &mut intermediate, |index, layout, surface| {
                        let buffer = self
                            .pending
                            .cache()
                            .acquire(layout.bytes, false, c"mfrp_zs");
                        // SAFETY: The pass supplies separate scratch slots.
                        // Publish null on failure and retain earlier successes.
                        unsafe {
                            (*state.scratch)[index as usize] =
                                buffer.map_or(core::ptr::null_mut(), |bo| bo.as_ptr().cast());
                        }
                        let Some(bo) = buffer else { return false };
                        *surface = layout.surface(bo.as_ptr(), true);
                        true
                    });
            if !ok {
                // Retain any scratch BOs allocated before the failure.
                return self.report(Failure::Scratch);
            }
            // SAFETY: The job copies the pair. As before, attachment errors
            // mark the job failed and are reported at submission.
            unsafe { (self.ops.targets)(self.recording.pass).install(&intermediate) };
        }
        // SAFETY: The job's eight targets remain live through aspect setup.
        targets::preserve_colors(unsafe { &mut *state.colors }, state.count);
        true
    }

    fn visibility(&self) -> bool {
        // SAFETY: The locked pass owns the visibility table and each allocated
        // counter BO until all synchronization and result publication finish.
        let blocks = unsafe { (self.ops.visibility)(self.context) };
        for index in 0..pass::MAX_COUNTERS / pass::COUNTERS {
            // SAFETY: Both bounds follow the native visibility table capacity.
            let buffer = unsafe { (*blocks.buffers)[index] };
            if buffer.is_null() {
                continue;
            }
            // SAFETY: Submission has completed. Native backends may override
            // bo_sync and must see allocated buffers even without a mapping.
            if !unsafe { self.pending.queue().sync(buffer) } {
                return false;
            }
            // SAFETY: Inspect the retained mapping only after synchronization.
            let mapping = unsafe { (*buffer).map };
            if !mapping.is_null() {
                let first = index * pass::COUNTERS;
                // SAFETY: Each mapped BO supplies a full counter block and the
                // pass has a mode for every slot. Only active results require
                // storage, as checked when the counter was assigned.
                unsafe {
                    read_visibility(
                        &*blocks.modes.add(first).cast(),
                        &*mapping.cast(),
                        blocks.results.wrapping_add(first * 8),
                        blocks.add,
                    );
                }
            }
        }
        true
    }

    fn step(&self, step: FinishStep) -> bool {
        use FinishStep::*;
        match step {
            PreserveTargets => {
                if !self.preserve() {
                    return false;
                }
                let r = &self.recording;
                // SAFETY: Split diagnostics use the locked job counts before
                // preparing mirrors, encoding or starting a new job.
                unsafe {
                    *r.draws = v3d::job_draw_count(r.job);
                    *r.buffers = *r.job_buffers;
                }
                true
            }
            Drain => {
                self.pending.drain();
                true
            }
            PrepareMirrors => {
                // SAFETY: Only a split with a registered hook reaches this
                // step. The native pass still owns its preparation context.
                unsafe { (self.ops.prepare)(self.recording.pass) };
                true
            }
            CopyShadows => {
                if !self.copy() {
                    return false;
                }
                self.start.set(v3d::now_ns());
                true
            }
            Encode => {
                let r = &self.recording;
                // SAFETY: This exclusive recording owns current command
                // mappings. Split failures leave submission storage untouched.
                let ok = unsafe { v3d::finish_compiler_job(r.job, r.commands, r.reason != 0) };
                if !ok && r.reason == 0 {
                    // SAFETY: A final encode failure reports the current count.
                    // Split failures retain the earlier diagnostic snapshot.
                    unsafe { *r.buffers = *r.job_buffers };
                }
                ok || self.report(Failure::Encoding)
            }
            RecordSplit | RecordFinal | RecordFailure => {
                self.record(step);
                true
            }
            PublishTime => {
                if !self.queued() {
                    self.add_gpu_time();
                }
                let r = &self.recording;
                if !r.output.is_null() {
                    // SAFETY: The optional caller slot stays writable through completion.
                    unsafe { r.output.write(*r.gpu_us) };
                }
                true
            }
            TryShare => self.submit(true),
            Submit => self.submit(false) || self.report(Failure::Submission),
            Visibility => self.visibility() || self.report(Failure::Visibility),
            InvalidateColors => {
                self.pass.invalidate_colors();
                true
            }
            ReleaseShadows => {
                self.pass.release_shadows();
                true
            }
            InvalidateDepthStencil => {
                // SAFETY: The completed job retains each stored target.
                let d = unsafe { (self.ops.depth)(self.context) };
                // SAFETY: Both arrays are initialized and stable under the
                // compiler lock. Copy the handles before mutating cache state.
                let buffers = unsafe { Aspect::invalidations(&*d.aspects, &*d.scratch) };
                for buffer in buffers.into_iter().flatten() {
                    // SAFETY: Each stored non-temporary aspect owns a live BO.
                    let handle = unsafe { (*buffer).handle };
                    self.pending.cache().invalidate(handle, 0);
                }
                true
            }
            CacheColors => {
                // SAFETY: Cache operations retain the pass's final targets.
                let state = unsafe { (self.ops.colors)(self.context) };
                for index in 0..state.job.targets {
                    // SAFETY: The pass owns eight initialized color slots.
                    let target = unsafe { &(*state.targets)[index as usize] };
                    if target.stored() {
                        let keep = state
                            .job
                            .keep_mip(state.root, state.failed, target.resolves());
                        let cache = self.pending.cache();
                        if keep {
                            // SAFETY: A retained mip has a live root and a single stored BO.
                            unsafe { cache.store_mip((self.ops.mip)(self.context, index)) };
                        } else {
                            // SAFETY: This selected color target has a live BO.
                            let handle = unsafe { (*target.buffer()).handle };
                            cache.invalidate(handle, state.sid);
                        }
                    }
                }
                true
            }
            Restart => {
                let r = &self.recording;
                // SAFETY: Log the current job number and saved split counts
                // while the pass is locked and before destroying this job.
                // All five variadic arguments are C unsigned ints.
                unsafe {
                    (self.ops.log)(
                        c"mfrp: pass %ux%u split: job %u ran %u draws, %u BOs".as_ptr(),
                        r.width,
                        r.height,
                        *r.jobs,
                        *r.draws,
                        *r.buffers,
                    );
                }
                // SAFETY: The submitted split is complete. Its storage can
                // now be destroyed before reusing the same job address.
                unsafe { v3d::destroy_job(self.recording.job) };
                // SAFETY: Destruction releases the previous job only. Copy
                // the retained pass targets before applying load actions.
                let state = unsafe { (self.ops.colors)(self.context) };
                // SAFETY: The pass's complete color array is initialized.
                let mut colors = unsafe { *state.targets };
                targets::load_colors(&mut colors, state.job.targets, state.job.jobs);
                // SAFETY: The new job copies all selected targets in this call.
                let ok = unsafe { (self.ops.targets)(self.recording.pass).begin(&colors, true) };
                ok || self.report(Failure::Restart(state.job.targets))
            }
        }
    }

    pub(super) fn submit(&self, share: bool) -> bool {
        // SAFETY: The encoder keeps this surface until pass end. Waiting
        // for earlier jobs cannot replace the recording's destination.
        let s = unsafe { (self.ops.share)(self.context) };
        if share && !resources::can_share(!s.surface.is_null(), s.writes_memory, s.failed) {
            return false;
        }
        #[cfg(feature = "comparison")]
        if share && !s.callback {
            return false;
        }
        resources::submit(share, |step| {
            match step {
                #[cfg(feature = "comparison")]
                Step::FlushEarlier | Step::Join | Step::TrackShared => {
                    // SAFETY: The fixture retains its registered operations
                    // and the complete recording under the compiler lock.
                    unsafe { (self.ops.submit)(self.context, step) }
                }
                #[cfg(not(feature = "comparison"))]
                Step::FlushEarlier => {
                    if !s.surface.is_null() {
                        self.pending.submit_shared();
                    }
                    true
                }
                #[cfg(not(feature = "comparison"))]
                Step::Join => {
                    let r = &self.recording;
                    // SAFETY: The compiler lock is held and the compositor
                    // lock is free on this thread. An accepted part stays
                    // queued with a stationary job and receipt until retirement.
                    let joined = unsafe {
                        pectin_graphics_compositor::compiler::join(s.surface, r.job, r.receipt)
                    };
                    if joined {
                        // SAFETY: Only this recording writes its shared flag.
                        // The compositor may already be publishing the receipt.
                        unsafe { r.shared.write(true) };
                    }
                    joined
                }
                #[cfg(not(feature = "comparison"))]
                Step::TrackShared => {
                    // SAFETY: MakeRoom reserved capacity. Publish the ticket
                    // and queue entry after marking the accepted part's output.
                    unsafe { (self.ops.submit)(self.recording.pass) };
                    true
                }
                Step::CanQueue => {
                    // SAFETY: Sample the live job and tracked output together.
                    let q = unsafe { (self.ops.queue)(self.context) };
                    let queued = resources::pass_queues(q.ticket, q.queued_compute);
                    // SAFETY: The pass retains its output and the job's
                    // optional first color buffer during this locked query.
                    unsafe { (*q.output).queues(&q.job, queued, q.target) }
                }
                Step::MakeRoom => {
                    self.pending.make_room();
                    true
                }
                Step::Mark | Step::Invalidate => {
                    self.pass.mark(matches!(step, Step::Mark));
                    true
                }
                Step::FinishCopies => self.pass.copies(),
                Step::WaitInputs => self.pass.bindings(true, Binding::input_wait, |input| {
                    self.pending.wait(input.access);
                    // SAFETY: The writer hook observes the same live input
                    // after the storage wait has retired all conflicting jobs.
                    !input.writer
                        || unsafe { self.pending.queue().wait_writer(input.access.handle) }
                }),
                Step::SubmitSync => {
                    // SAFETY: The locked pass owns the completed submission
                    // and retains its buffers through this synchronous call.
                    unsafe { self.pending.queue().submit(self.recording.commands) }
                }
                Step::SubmitAsync => {
                    let timing = self.ops.fail_ticket.and_then(|fail_ticket| {
                        let traced = v3d::tracing();
                        // Diagnostic builds sample the submission clock even
                        // when the per-frame trace flag is currently off.
                        let _ = v3d::now_ns();
                        if !traced {
                            return None;
                        }
                        self.pending.drain();
                        let start = v3d::now_ns();
                        if !self.pass.copies() {
                            // SAFETY: The ticket belongs to this queued pass.
                            unsafe { fail_ticket(self.context) };
                        }
                        let end = v3d::now_ns();
                        Some((end.wrapping_sub(start), end))
                    });
                    let r = &self.recording;
                    let queue = self.pending.queue();
                    // SAFETY: This unshared pass owns its post-sync and
                    // receipt slots until publication, including on failure.
                    let receipt = unsafe {
                        let receipt = queue.enqueue(r.commands, r.post);
                        r.receipt.write(receipt);
                        receipt
                    };
                    if receipt == 0 {
                        return false;
                    }
                    self.pass.bindings(false, Binding::write_handle, |handle| {
                        // SAFETY: The accepted job owns this bound writer.
                        unsafe { queue.note_write(handle, receipt) };
                        true
                    });
                    // SAFETY: All writes are now recorded. Publish once.
                    unsafe { (self.ops.publish)(self.context) };
                    if let Some((copies, start)) = timing {
                        // SAFETY: The published receipt stays live under the lock.
                        unsafe { queue.wait(receipt) };
                        let elapsed = v3d::now_ns().wrapping_sub(start);
                        trace(|dst| {
                            write!(
                                dst,
                                "G{}x{}/c{}:{}",
                                r.width,
                                r.height,
                                copies / 1000,
                                elapsed / 1000
                            )
                        });
                    }
                    true
                }
            }
        })
    }
}

/// # Safety
/// Transfer a locked job as for Native::new, including a live root for mip.
/// The native caller retains the NUL-terminated diagnostic even on failure.
/// Only a successful enqueue keeps the pass alive beyond this call.
// SAFETY: Sole production completion entry in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_complete_pass(mip: bool, context: *mut c_void, ops: &Ops) -> bool {
    // SAFETY: Native state is retained through the final timing record.
    let job = unsafe { Native::new(context, ops) };
    let ok = resources::finish(mip, |step| job.step(step));
    let queued = job.queued();
    let r = &job.recording;
    let result = if ok {
        c"done".as_ptr()
    } else {
        r.error.cast_const()
    };
    // SAFETY: Even a failed final job retains the draw and buffer counts.
    // The logger consumes unsigned counts, a terminated status and a 64-bit
    // duration before any unqueued pass is released under the same lock.
    unsafe {
        let draws = (*r.draws_done).wrapping_add(v3d::job_draw_count(r.job));
        (ops.log)(
            c"mfrp: pass %ux%u, %u draws in %u job(s), %u BOs in the last: %s (%llu us)".as_ptr(),
            r.width,
            r.height,
            draws,
            *r.jobs,
            *r.job_buffers,
            result,
            *r.gpu_us,
        );
        if !queued {
            ops.pending.storage.release(r.pass);
        }
    }
    ok
}

#[repr(C)]
struct Barrier {
    failed: *mut bool,
    barriers: *mut u32,
    draws: *const u32,
    prepare: bool,
}

const _: () = {
    assert!(size_of::<Barrier>() == 32 && align_of::<Barrier>() == 8);
    assert!(offset_of!(Barrier, failed) == 0 && offset_of!(Barrier, barriers) == 8);
    assert!(offset_of!(Barrier, draws) == 16 && offset_of!(Barrier, prepare) == 24);
};

/// # Safety
/// For a live pass, lock must acquire the compiler mutex and lend the
/// disjoint pass flags and job count. The job then meets Native::new's
/// requirements. The pass survives any restart. Unlock releases the mutex.
/// Supply a separate error span with a writable first byte even at size zero.
// SAFETY: Sole production barrier entry in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_complete_barrier(
    pass: *mut c_void,
    context: *mut c_void,
    ops: &Ops,
    lock: unsafe extern "C" fn(*mut c_void) -> Barrier,
    unlock: unsafe extern "C" fn(),
    error: *mut u8,
    size: usize,
) -> bool {
    // SAFETY: The native entry always requires a writable first byte.
    unsafe { error.write(0) };
    if pass.is_null() {
        // SAFETY: The caller supplies the writable diagnostic span.
        unsafe { super::report(error, size, format_args!("barrier outside a render pass")) };
        return false;
    }
    // SAFETY: A non-null pass stays live through unlock.
    let Barrier {
        failed,
        barriers,
        draws,
        prepare,
    } = unsafe { lock(pass) };
    // SAFETY: Snapshot the prior job before any callback may replace it.
    let prior_failure = unsafe { *failed };
    let count = if prior_failure {
        0
    } else {
        // SAFETY: A live recording owns an initialized job.
        unsafe { *draws }
    };
    // SAFETY: The barrier holds the lock through any split and restart.
    let job = unsafe { Native::new(context, ops) };
    let result = resources::barrier(prior_failure, count, prepare, |step| job.step(step));
    if matches!(result, resources::Barrier::Failed) {
        // SAFETY: The caller supplied this capacity. A rejected split
        // keeps the more specific diagnostic from its failed operation.
        unsafe {
            super::report(
                error,
                size,
                format_args!("barrier in a render pass that has failed"),
            )
        };
    }
    // SAFETY: All callbacks have returned. No references to these pass
    // fields are held across any call that could read or replace them.
    let ok = unsafe { result.record(&mut *failed, &mut *barriers) };
    // SAFETY: The pass flags have been published and all borrows ended.
    unsafe { unlock() };
    ok
}
