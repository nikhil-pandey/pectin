//! Submission, completion and continuation under the compiler lock.
//! A completion owns the temporary submission, counters and timing. Native
//! projections borrow the live pass after earlier waits, copies and publication.

use super::{Pass, Texture, pending, read_visibility};
use crate::compiler_ffi::startup;
use crate::pass::{
    self,
    targets::{self, Aspect, Color},
};
use crate::render::draw::trace;
use crate::resources::{self, Binding, FinishStep, Job, Step};
use crate::shadow_ffi::{CopyOps, storage::Mip};
use core::ffi::{c_char, c_int, c_void};
use core::mem::offset_of;
use core::ptr;
use pectin_graphics_layout::transfer::Buffer;
use pectin_graphics_v3d::compiler as v3d;
use std::io::Write;

#[repr(C)]
struct Share {
    surface: *const c_void,
    writes_memory: bool,
    failed: bool,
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
    job: *mut c_void,
    gpu_us: *mut u64,
    draws_done: *mut u32,
    receipt: *mut u64,
    shared: *mut bool,
    post: *mut bool,
    width: u32,
    height: u32,
    target: *const *mut Buffer,
    job_buffers: *const u32,
    jobs: *const u32,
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
struct Ops {
    prepare: unsafe extern "C" fn(*mut c_void),
    submit: unsafe extern "C" fn(*mut c_void),
    copies: CopyOps,
    share: unsafe extern "C" fn(*mut c_void) -> Share,
    queue: unsafe extern "C" fn(*mut c_void) -> Queue,
    pending: &'static pending::Ops,
    recording: unsafe extern "C" fn(*mut c_void) -> Recording,
    publish: unsafe extern "C" fn(*mut c_void, &v3d::RenderCommands),
    preserve: unsafe extern "C" fn(*mut c_void) -> Preserve,
    targets: unsafe extern "C" fn(*mut c_void) -> super::start::Targets,
    colors: unsafe extern "C" fn(*mut c_void) -> Colors,
    mip: unsafe extern "C" fn(*mut c_void, u32, *const Texture, u64) -> Mip,
    depth: unsafe extern "C" fn(*mut c_void) -> Depth,
    visibility: unsafe extern "C" fn(*mut c_void) -> Visibility,
    fail_ticket: Option<unsafe extern "C" fn(*mut c_void)>,
    log: unsafe extern "C" fn(*const c_char, ...),
}

const _: () = {
    assert!(size_of::<Share>() == 16 && align_of::<Share>() == 8);
    assert!(offset_of!(Share, surface) == 0 && offset_of!(Share, writes_memory) == 8);
    assert!(offset_of!(Share, failed) == 9);
    assert!(size_of::<Queue>() == 40 && align_of::<Queue>() == 8);
    assert!(offset_of!(Queue, job) == 0 && offset_of!(Queue, ticket) == 20);
    assert!(offset_of!(Queue, queued_compute) == 21 && offset_of!(Queue, output) == 24);
    assert!(offset_of!(Queue, target) == 32);
    assert!(size_of::<Recording>() == 80 && align_of::<Recording>() == 8);
    assert!(offset_of!(Recording, job) == 0 && offset_of!(Recording, gpu_us) == 8);
    assert!(offset_of!(Recording, draws_done) == 16 && offset_of!(Recording, receipt) == 24);
    assert!(offset_of!(Recording, shared) == 32 && offset_of!(Recording, post) == 40);
    assert!(offset_of!(Recording, width) == 48 && offset_of!(Recording, height) == 52);
    assert!(offset_of!(Recording, target) == 56 && offset_of!(Recording, job_buffers) == 64);
    assert!(offset_of!(Recording, jobs) == 72);
    assert!(size_of::<v3d::RenderCommands>() == 568 && align_of::<v3d::RenderCommands>() == 8);
    assert!(size_of::<Preserve>() == 56 && align_of::<Preserve>() == 8);
    assert!(offset_of!(Preserve, scratch) == 48 && offset_of!(Preserve, count) == 24);
    assert!(offset_of!(Preserve, colors) == 32 && offset_of!(Preserve, next) == 40);
    assert!(
        size_of::<Colors>() == 40
            && align_of::<Colors>() == 8
            && offset_of!(Colors, failed) == 20
            && offset_of!(Colors, targets) == 24
            && offset_of!(Colors, sid) == 32
    );
    assert!(size_of::<Depth>() == 16 && align_of::<Depth>() == 8);
    assert!(offset_of!(Depth, aspects) == 0 && offset_of!(Depth, scratch) == 8);
    assert!(size_of::<Visibility>() == 32 && align_of::<Visibility>() == 8);
    assert!(offset_of!(Visibility, modes) == 0 && offset_of!(Visibility, buffers) == 8);
    assert!(offset_of!(Visibility, results) == 16 && offset_of!(Visibility, add) == 24);
    assert!(size_of::<Ops>() == 136 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, prepare) == 0 && offset_of!(Ops, submit) == 8);
    assert!(offset_of!(Ops, copies) == 16);
    assert!(offset_of!(Ops, share) == 32 && offset_of!(Ops, queue) == 40);
    assert!(offset_of!(Ops, pending) == 48 && offset_of!(Ops, recording) == 56);
    assert!(offset_of!(Ops, publish) == 64 && offset_of!(Ops, preserve) == 72);
    assert!(offset_of!(Ops, targets) == 80);
    assert!(offset_of!(Ops, colors) == 88 && offset_of!(Ops, mip) == 96);
    assert!(offset_of!(Ops, depth) == 104);
    assert!(offset_of!(Ops, visibility) == 112);
    assert!(offset_of!(Ops, fail_ticket) == 120 && offset_of!(Ops, log) == 128);
};

// SAFETY: compiler_abi.c owns this immutable set of projections into a
// locked mfrp_pass. mfcs_pass.h checks their layouts and the barrier fields.
unsafe extern "C" {
    static pectin_completion_ops: Ops;
    fn pectin_barrier_state(pass: *mut c_void) -> Barrier;
}

// mfv3d_device_abi.c checks the four frame counter reasons against mfv3d.h.
#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Reason {
    Final = 0,
    List = 1,
    Resource = 2,
    Barrier = 3,
}

enum Failure {
    Scratch,
    Restart(u32),
    Encoding,
    Submission,
    Visibility,
}

struct Completion {
    context: *mut c_void,
    ops: &'static Ops,
    pending: pending::Pending<'static>,
    pass: pending::Pass<'static>,
    recording: Recording,
    reason: Reason,
    error: *mut c_char,
    size: usize,
    commands: v3d::RenderCommands,
    draws: u32,
    buffers: u32,
    start: u64,
    root: *const Texture,
    next_gen: u64,
    output: *mut u64,
}

impl Completion {
    /// # Safety
    /// Keep the recording pass and split preparation live under the compiler
    /// lock. Lend an exclusive diagnostic and retain all GPU resources through
    /// completion. The pass can be released only after its last operation.
    unsafe fn new(context: *mut c_void, reason: Reason, error: *mut c_char, size: usize) -> Self {
        // SAFETY: The table and its pending queue have process lifetime.
        let ops = unsafe { &pectin_completion_ops };
        // SAFETY: The recording pass outlives each wait on earlier jobs.
        let pending = unsafe { pending::Pending::locked(ops.pending) };
        // SAFETY: The caller owns this pass throughout completion.
        let recording = unsafe { (ops.recording)(context) };
        // SAFETY: The recording pass is distinct from every earlier job.
        let pass = unsafe { pending.recording(context) };
        Self {
            context,
            ops,
            pending,
            pass,
            recording,
            reason,
            error,
            size,
            commands: v3d::RenderCommands::default(),
            draws: 0,
            buffers: 0,
            start: 0,
            root: ptr::null(),
            next_gen: 0,
            output: ptr::null_mut(),
        }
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
                    self.error,
                    self.size,
                    c"out of GPU memory for depth/stencil between jobs (%ux%u)".as_ptr(),
                    r.width,
                    r.height,
                ),
                Failure::Restart(count) => snprintf(
                    self.error,
                    self.size,
                    c"render job set-up failed (%ux%u, %u targets)".as_ptr(),
                    r.width,
                    r.height,
                    count,
                ),
                Failure::Encoding => snprintf(
                    self.error,
                    self.size,
                    c"render job encoding failed (%u BOs)".as_ptr(),
                    self.buffers,
                ),
                Failure::Submission => snprintf(
                    self.error,
                    self.size,
                    c"render job submit failed (kr 0x%x)".as_ptr(),
                    self.pending.queue().last_status(),
                ),
                Failure::Visibility => snprintf(
                    self.error,
                    self.size,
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
        let us = unsafe { self.pending.queue().last_job_us() };
        let total = self.recording.gpu_us;
        // SAFETY: No other thread updates this locked pass's accumulated time.
        unsafe { total.write(total.read().wrapping_add(us)) };
    }

    fn record(&self, step: FinishStep) {
        let ns = v3d::now_ns().wrapping_sub(self.start);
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
        unsafe { v3d::record_render_pass(ns, job, self.reason as u32, pending) };
        if split {
            self.add_gpu_time();
            // SAFETY: PreserveTargets saved the draw count before preparation.
            // The prior jobs' total is a separate, exclusive pass field.
            unsafe {
                r.draws_done
                    .write(r.draws_done.read().wrapping_add(self.draws))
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

    fn copy(&self) -> bool {
        // SAFETY: The caller lends the current copied cursor exclusively.
        // Only older passes can retire while this pass's slots are pinned.
        unsafe {
            let shadows = (self.ops.pending.storage.shadows)(self.context);
            shadows.copy(
                self.context,
                &self.ops.copies,
                self.pending,
                self.error,
                self.size,
            )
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
            unsafe { (self.ops.targets)(self.context).install(&intermediate) };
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

    fn step(&mut self, step: FinishStep) -> bool {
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
                    self.draws = v3d::job_draw_count(r.job);
                    self.buffers = *r.job_buffers;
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
                unsafe { (self.ops.prepare)(self.context) };
                true
            }
            CopyShadows => {
                if !self.copy() {
                    return false;
                }
                self.start = v3d::now_ns();
                true
            }
            Encode => {
                let r = &self.recording;
                // SAFETY: This exclusive recording owns current command
                // mappings. Split failures leave submission storage untouched.
                let ok = unsafe { self.commands.finish(r.job, self.reason != Reason::Final) };
                if !ok && self.reason == Reason::Final {
                    // SAFETY: A final encode failure reports the current count.
                    // Split failures retain the earlier diagnostic snapshot.
                    unsafe { self.buffers = *r.job_buffers };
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
                if !self.output.is_null() {
                    // SAFETY: The optional caller slot stays writable through completion.
                    unsafe { self.output.write(*r.gpu_us) };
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
                        let keep = state.job.keep_mip(
                            !self.root.is_null(),
                            state.failed,
                            target.resolves(),
                        );
                        let cache = self.pending.cache();
                        if keep {
                            // SAFETY: A retained mip has a live root and a single stored BO.
                            unsafe {
                                cache.store_mip((self.ops.mip)(
                                    self.context,
                                    index,
                                    self.root,
                                    self.next_gen,
                                ))
                            };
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
                        self.draws,
                        self.buffers,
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
                let ok = unsafe { (self.ops.targets)(self.context).begin(&colors, true) };
                ok || self.report(Failure::Restart(state.job.targets))
            }
        }
    }

    fn submit(&self, share: bool) -> bool {
        // SAFETY: The encoder keeps this surface until pass end. Waiting
        // for earlier jobs cannot replace the recording's destination.
        let s = unsafe { (self.ops.share)(self.context) };
        if share && !resources::can_share(!s.surface.is_null(), s.writes_memory, s.failed) {
            return false;
        }
        resources::submit(share, |step| {
            match step {
                Step::FlushEarlier => {
                    if !s.surface.is_null() {
                        self.pending.submit_shared();
                    }
                    true
                }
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
                Step::TrackShared => {
                    // SAFETY: MakeRoom reserved capacity. Publish the ticket
                    // and queue entry after marking the accepted part's output.
                    unsafe { (self.ops.submit)(self.context) };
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
                    unsafe { self.pending.queue().submit(&self.commands) }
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
                        let receipt = queue.enqueue(&self.commands, r.post);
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
                    unsafe { (self.ops.publish)(self.context, &self.commands) };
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
/// Own the locked pass and all its resources through this split. The error
/// buffer stays writable and disjoint from the pass, even across preparation.
pub(super) unsafe fn split(
    pass: *mut c_void,
    reason: Reason,
    error: *mut c_char,
    size: usize,
) -> bool {
    // SAFETY: Snapshot the registered hook before replacing the current job.
    let prepare = unsafe { pectin_barrier_state(pass) }.prepare;
    // SAFETY: The draw retains this recording through the synchronous restart.
    let mut job = unsafe { Completion::new(pass, reason, error, size) };
    resources::split(prepare, |step| job.step(step))
}

/// # Safety
/// Enter unlocked. Consume the open pass, retaining its resources and any
/// supplied root through submission. Lend a disjoint timing slot or null and
/// an exclusive error span with a writable first byte even at zero capacity.
// SAFETY: Metal's render encoder uses the signature in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_pass_end_mip(
    pass: *mut c_void,
    root: *const Texture,
    next_gen: u64,
    gpu_us: *mut u64,
    error: *mut u8,
    size: usize,
) -> c_int {
    // SAFETY: Forward the open pass and its original output spans.
    unsafe { end(pass, root, next_gen, gpu_us, error, size) }.into()
}

/// # Safety
/// Transfer a live pass as for mfrp_pass_end_mip without a mip chain.
/// Supply a nonempty diagnostic and an optional disjoint timing slot.
#[cfg(any(
    native_pipeline_test,
    native_mfcs_test,
    native_depth_stencil,
    native_open_passes
))]
pub(crate) unsafe fn end_pass(pass: *mut c_void, gpu_us: *mut u64, error: &mut [u8]) -> bool {
    // SAFETY: Each fixture supplies a nonempty exclusive diagnostic.
    unsafe {
        end(
            pass,
            ptr::null(),
            0,
            gpu_us,
            error.as_mut_ptr(),
            error.len(),
        )
    }
}

/// # Safety
/// The pass, root and outputs must meet mfrp_pass_end_mip's contract.
unsafe fn end(
    pass: *mut c_void,
    root: *const Texture,
    next_gen: u64,
    gpu_us: *mut u64,
    error: *mut u8,
    size: usize,
) -> bool {
    // SAFETY: Both outputs are initialized before checking the pass or locking.
    unsafe {
        error.write(0);
        if !gpu_us.is_null() {
            gpu_us.write(0);
        }
    }
    if pass.is_null() {
        return false;
    }
    // SAFETY: The caller enters unlocked, retains the mip and both outputs
    // and transfers exclusive access to this pass until publication or release.
    unsafe {
        startup::locked(|_| {
            let mut job = Completion::new(pass, Reason::Final, error.cast(), size);
            job.root = root;
            job.next_gen = next_gen;
            job.output = gpu_us;
            job.finish()
        })
    }
}

impl Completion {
    fn finish(mut self) -> bool {
        let ok = resources::finish(!self.root.is_null(), |step| self.step(step));
        let queued = self.queued();
        let r = &self.recording;
        let result = if ok {
            c"done".as_ptr()
        } else {
            self.error.cast_const()
        };
        // SAFETY: Even a failed final job retains the draw and buffer counts.
        // The logger consumes unsigned counts, a terminated status and a 64-bit
        // duration before any unqueued pass is released under the same lock.
        unsafe {
            let draws = (*r.draws_done).wrapping_add(v3d::job_draw_count(r.job));
            (self.ops.log)(
                c"mfrp: pass %ux%u, %u draws in %u job(s), %u BOs in the last: %s (%llu us)"
                    .as_ptr(),
                r.width,
                r.height,
                draws,
                *r.jobs,
                *r.job_buffers,
                result,
                *r.gpu_us,
            );
            if !queued {
                self.ops.pending.storage.release(self.context);
            }
        }
        ok
    }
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
/// Enter unlocked with a live pass or null. Retain all pass storage across
/// preparation and restart. Supply an exclusive diagnostic with a writable
/// first byte even at zero capacity.
// SAFETY: Metal's barrier entry is declared in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_pass_barrier(pass: *mut c_void, error: *mut u8, size: usize) -> c_int {
    // SAFETY: The encoder lends this recording and the diagnostic span.
    unsafe { barrier(pass, error, size) }.into()
}

/// # Safety
/// Meet the recording and diagnostic requirements of mfrp_pass_barrier.
pub(crate) unsafe fn barrier(pass: *mut c_void, error: *mut u8, size: usize) -> bool {
    // SAFETY: The native entry always requires a writable first byte.
    unsafe { error.write(0) };
    if pass.is_null() {
        // SAFETY: The caller supplies the writable diagnostic span.
        unsafe { super::report(error, size, format_args!("barrier outside a render pass")) };
        return false;
    }
    // SAFETY: Enter unlocked and hold the pass through publication of the
    // failure flag and barrier count, including a possible job restart.
    unsafe { startup::locked(|_| locked_barrier(pass, error, size)) }
}

/// # Safety
/// The live pass and diagnostic must stay exclusive under the compiler lock.
unsafe fn locked_barrier(pass: *mut c_void, error: *mut u8, size: usize) -> bool {
    // SAFETY: The pass stays live until the barrier flags are published.
    let Barrier {
        failed,
        barriers,
        draws,
        prepare,
    } = unsafe { pectin_barrier_state(pass) };
    // SAFETY: Snapshot the prior job before any callback may replace it.
    let prior_failure = unsafe { *failed };
    let count = if prior_failure {
        0
    } else {
        // SAFETY: A live recording owns an initialized job.
        unsafe { *draws }
    };
    // SAFETY: The barrier holds the lock through any split and restart.
    let mut job = unsafe { Completion::new(pass, Reason::Barrier, error.cast(), size) };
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
    unsafe { result.record(&mut *failed, &mut *barriers) }
}

/// # Safety
/// Own the open pass, shadow buffers and compiler queue through this
/// synchronous copy or submission. Only earlier passes may retire.
#[cfg(any(native_mip_cache, native_shared_jobs))]
pub(crate) unsafe fn fixture_complete(pass: *mut c_void, error: Option<&mut [u8]>) -> bool {
    let (message, capacity) = error.map_or((ptr::null_mut(), 0), |buf| {
        (buf.as_mut_ptr().cast(), buf.len())
    });
    // SAFETY: The pass and optional diagnostic outlive both operations.
    let job = unsafe { Completion::new(pass, Reason::Final, message, capacity) };
    if message.is_null() {
        job.submit(false)
    } else {
        job.copy()
    }
}
