//! Submission, completion and continuation under the compiler lock.
//! Keep only raw field addresses across waits, copies and publication. A
//! shared compositor job can publish the pass receipt on a different thread.

use super::{Pass, Texture, pending, read_visibility, record::Record};
use crate::compiler_ffi::startup;
use crate::pass::{
    self,
    targets::{self, Aspect},
};
use crate::render::draw::trace;
use crate::resources::{self, Binding, FinishStep, Step};
use crate::shadow_ffi::CopyOps;
use core::ffi::{c_char, c_int, c_void};
use core::mem::offset_of;
use core::ptr;
use pectin_graphics_v3d::compiler as v3d;
use std::io::Write;

#[repr(C)]
struct Ops {
    submit: unsafe extern "C" fn(*mut c_void),
    copies: CopyOps,
    publish: unsafe extern "C" fn(*mut c_void, &v3d::RenderCommands),
    fail_ticket: Option<unsafe extern "C" fn(*mut c_void)>,
}

const _: () = {
    assert!(size_of::<v3d::RenderCommands>() == 568 && align_of::<v3d::RenderCommands>() == 8);
    assert!(size_of::<Ops>() == 40 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, submit) == 0 && offset_of!(Ops, copies) == 8);
    assert!(offset_of!(Ops, publish) == 24 && offset_of!(Ops, fail_ticket) == 32);
};

// SAFETY: The locked pending queue and diagnostic hooks have the checked
// layout in mfcs_pass.h and remain live throughout the process.
unsafe extern "C" {
    static pectin_completion_ops: Ops;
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
    record: *mut Record,
    job: *mut c_void,
    width: u32,
    height: u32,
    ops: &'static Ops,
    pending: pending::Pending<'static>,
    pass: pending::Pass<'static>,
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
        let pending = unsafe { pending::Pending::locked(startup::state().pending) };
        let record = context.cast::<Record>();
        // SAFETY: The embedded job retains its address across restarts.
        let (job, width, height) = unsafe {
            (
                (&raw mut (*record).job).cast(),
                (*record).width,
                (*record).height,
            )
        };
        // SAFETY: The recording pass is distinct from every earlier job.
        let pass = unsafe { pending.recording(context) };
        Self {
            record,
            job,
            width,
            height,
            ops,
            pending,
            pass,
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

        // SAFETY: The caller retains the disjoint output through completion.
        // Encoding failures have saved a buffer count. Only a failed submit
        // samples the backend status. Both values are C unsigned ints.
        unsafe {
            match failure {
                Failure::Scratch => snprintf(
                    self.error,
                    self.size,
                    c"out of GPU memory for depth/stencil between jobs (%ux%u)".as_ptr(),
                    self.width,
                    self.height,
                ),
                Failure::Restart(count) => snprintf(
                    self.error,
                    self.size,
                    c"render job set-up failed (%ux%u, %u targets)".as_ptr(),
                    self.width,
                    self.height,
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
        unsafe { (*self.record).shared || (*self.record).receipt != 0 }
    }

    fn add_gpu_time(&self) {
        // SAFETY: The compiler lock keeps the IOKit backend stable.
        let us = unsafe { self.pending.queue().last_job_us() };
        // SAFETY: No other thread updates this locked pass's accumulated time.
        unsafe { (*self.record).gpu_us = (*self.record).gpu_us.wrapping_add(us) };
    }

    fn record(&self, step: FinishStep) {
        let ns = v3d::now_ns().wrapping_sub(self.start);

        let split = matches!(step, FinishStep::RecordSplit);
        let pending = if !split && self.queued() {
            self.pending.count()
        } else {
            0
        };
        let job = if matches!(step, FinishStep::RecordFailure) {
            core::ptr::null()
        } else {
            self.job.cast_const()
        };
        // SAFETY: Until retirement or restart the job keeps both command
        // list metadata and the pending pass's first target live.
        unsafe { v3d::record_render_pass(ns, job, self.reason as u32, pending) };
        if split {
            self.add_gpu_time();
            // SAFETY: PreserveTargets saved the draw count before preparation.
            // The prior jobs' total is a separate, exclusive pass field.
            unsafe {
                (*self.record).draws_done = (*self.record).draws_done.wrapping_add(self.draws);
            };
        } else if v3d::tracing() {
            // SAFETY: The pass and first target slot remain live until
            // publication is complete, including on a failed submission.
            let bo = unsafe { (*self.record).rts[0].surf.bo };
            if bo.is_null() {
                return;
            }
            // SAFETY: Only the completed draw count and retained BO handle
            // are needed on failure. The prior splits use unsigned addition.
            let (draws, handle) = unsafe {
                (
                    (*self.record)
                        .draws_done
                        .wrapping_add(v3d::job_draw_count(self.job)),
                    (*bo).handle,
                )
            };
            trace(|dst| {
                write!(
                    dst,
                    "P{}x{}/h{handle}/d{draws}:{}",
                    self.width,
                    self.height,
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
            let shadows = (startup::state().pending.storage.shadows)(self.record.cast());
            shadows.copy(
                self.record.cast(),
                &self.ops.copies,
                self.pending,
                self.error,
                self.size,
            )
        }
    }

    fn preserve(&self) -> bool {
        let pass = self.record;
        // SAFETY: Snapshot the retained plan before scratch allocation.
        if unsafe { (*pass).zs_on } {
            // SAFETY: The next pair is exclusive and separate from the
            // current job's attachments and the scratch buffer slots.
            let (plan, next) = unsafe {
                (
                    Pass {
                        width: self.width,
                        height: self.height,
                        samples: (*pass).samples,
                        layers: (*pass).layers,
                        zs_format: (*pass).zs_fmt as u8,
                        has_depth: (*pass).has_depth,
                        has_stencil: (*pass).has_stencil,
                        zs_on: true,
                        status: pass::Status::Ready,
                    },
                    &mut (*pass).zs,
                )
            };
            let mut intermediate = [Aspect::default(); 2];
            let ok = plan.preserve_aspects(next, &mut intermediate, |index, layout, surface| {
                let buffer = self
                    .pending
                    .cache()
                    .acquire(layout.bytes, false, c"mfrp_zs");
                // SAFETY: The pass supplies separate scratch slots.
                // Publish null on failure and retain earlier successes.
                unsafe {
                    (*pass).zs_scratch[index as usize] =
                        buffer.map_or(ptr::null_mut(), |bo| bo.as_ptr());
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
            unsafe { super::start::Targets::new(self.record.cast()).install(&intermediate) };
        }
        // SAFETY: The job's eight targets remain live through aspect setup.
        targets::preserve_colors(unsafe { (*pass).job.colors() });
        true
    }

    fn visibility(&self) -> bool {
        // SAFETY: The locked pass owns the visibility table and each allocated
        // counter BO until all synchronization and result publication finish.
        let (modes, results, add) = unsafe {
            (
                (*self.record).vis_mode,
                (*self.record).vis_results,
                (*self.record).vis_add,
            )
        };
        for index in 0..pass::MAX_COUNTERS / pass::COUNTERS {
            // SAFETY: Both bounds follow the native visibility table capacity.
            let buffer = unsafe { (*self.record).vis_bo[index] };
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
                        &*modes.add(first).cast(),
                        &*mapping.cast(),
                        results.wrapping_add(first * 8),
                        add,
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

                // SAFETY: Split diagnostics use the locked job counts before
                // preparing mirrors, encoding or starting a new job.
                unsafe {
                    self.draws = v3d::job_draw_count(self.job);
                    self.buffers = v3d::job_buffer_count(self.job);
                }
                true
            }
            Drain => {
                self.pending.drain();
                true
            }
            PrepareMirrors => {
                let pass = self.record;
                // SAFETY: Only a split with a registered hook reaches this
                // step. The encoder keeps the callback and context live.
                unsafe {
                    let prepare = (*pass).prepare_split.expect("registered split preparation");
                    prepare((*pass).prepare_ctx);
                }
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
                // SAFETY: This exclusive recording owns current command
                // mappings. Split failures leave submission storage untouched.
                let ok = unsafe { self.commands.finish(self.job, self.reason != Reason::Final) };
                if !ok && self.reason == Reason::Final {
                    // SAFETY: A final encode failure reports the current count.
                    // Split failures retain the earlier diagnostic snapshot.
                    unsafe { self.buffers = v3d::job_buffer_count(self.job) };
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

                if !self.output.is_null() {
                    // SAFETY: The optional caller slot stays writable through completion.
                    unsafe { self.output.write((*self.record).gpu_us) };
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
                // SAFETY: Use the submitted pair, including any scratch
                // replacement. The next job's retained pair may differ.
                let buffers = unsafe {
                    targets::invalidations(&v3d::job_aspects(self.job), &(*self.record).zs_scratch)
                };
                for buffer in buffers.into_iter().flatten() {
                    // SAFETY: Each stored non-temporary aspect owns a live BO.
                    let handle = unsafe { (*buffer).handle };
                    self.pending.cache().invalidate(handle, 0);
                }
                true
            }
            CacheColors => {
                // SAFETY: Cache operations retain the pass's final targets
                // and the optional immutable mip root throughout this step.
                let (job, failed, sid) = unsafe {
                    (
                        Record::shape(self.record),
                        (*self.record).failed,
                        (*self.record).output.sid,
                    )
                };
                for index in 0..job.targets {
                    // SAFETY: The pass owns eight initialized color slots.
                    let target = unsafe { &(*self.record).rts[index as usize] };
                    if target.stored() {
                        let cache = self.pending.cache();
                        if job.keep_mip(!self.root.is_null(), failed, target.resolves()) {
                            // SAFETY: A retained mip has a live root and a single stored BO.
                            unsafe { cache.store_mip(&target.surf, &*self.root, self.next_gen) };
                        } else {
                            // SAFETY: This selected color target has a live BO.
                            let handle = unsafe { (*target.surf.bo).handle };
                            cache.invalidate(handle, sid);
                        }
                    }
                }
                true
            }
            Restart => {
                // SAFETY: Log the current job number and saved split counts
                // while the pass is locked and before destroying this job.
                // All five variadic arguments are C unsigned ints.
                unsafe {
                    (startup::state().log)(
                        c"mfrp: pass %ux%u split: job %u ran %u draws, %u BOs".as_ptr(),
                        self.width,
                        self.height,
                        (*self.record).njobs,
                        self.draws,
                        self.buffers,
                    );
                }
                // SAFETY: The submitted split is complete. Its storage can
                // now be destroyed before reusing the same job address.
                unsafe { v3d::destroy_job(self.job) };
                // SAFETY: Destruction releases the previous job only. Copy
                // the retained pass targets before applying load actions.
                let (job, mut colors) = unsafe { (Record::shape(self.record), (*self.record).rts) };
                targets::load_colors(&mut colors, job.targets, job.jobs);
                // SAFETY: The new job copies all selected targets in this call.
                let ok =
                    unsafe { super::start::Targets::new(self.record.cast()).begin(&colors, true) };
                ok || self.report(Failure::Restart(job.targets))
            }
        }
    }

    fn submit(&self, share: bool) -> bool {
        // SAFETY: The encoder keeps this surface until pass end. Waiting
        // for earlier jobs cannot replace the recording's destination.
        let (surface, writes, failed) = unsafe {
            (
                (*self.record).share,
                (*self.record).writes_memory,
                (*self.record).failed,
            )
        };
        if share && !resources::can_share(!surface.is_null(), writes, failed) {
            return false;
        }
        resources::submit(share, |step| {
            match step {
                Step::FlushEarlier => {
                    if !surface.is_null() {
                        self.pending.submit_shared();
                    }
                    true
                }
                Step::Join => {
                    // SAFETY: The compiler lock is held and the compositor
                    // lock is free on this thread. An accepted part stays
                    // queued with a stationary job and receipt until retirement.
                    let joined = unsafe {
                        pectin_graphics_compositor::compiler::join(
                            surface,
                            self.job,
                            &raw mut (*self.record).receipt,
                        )
                    };
                    if joined {
                        // SAFETY: Only this recording writes its shared flag.
                        // The compositor may already be publishing the receipt.
                        unsafe { (*self.record).shared = true };
                    }
                    joined
                }
                Step::TrackShared => {
                    // SAFETY: MakeRoom reserved capacity. Publish the ticket
                    // and queue entry after marking the accepted part's output.
                    unsafe { (self.ops.submit)(self.record.cast()) };
                    true
                }
                Step::CanQueue => {
                    // SAFETY: The compiler lock pins the client and output
                    // while sampling the current job's first color slot.
                    unsafe {
                        let queued = resources::pass_queues(
                            !(*self.record).ticket.is_null(),
                            self.pending.queue().queued_compute(),
                        );
                        (*self.record).output.queues(
                            &Record::shape(self.record),
                            queued,
                            v3d::job_first_buffer(self.job),
                        )
                    }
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
                            unsafe { fail_ticket(self.record.cast()) };
                        }
                        let end = v3d::now_ns();
                        Some((end.wrapping_sub(start), end))
                    });

                    let queue = self.pending.queue();
                    // SAFETY: This unshared pass owns its post-sync and
                    // receipt slots until publication, including on failure.
                    let receipt = unsafe {
                        let receipt =
                            queue.enqueue(&self.commands, &raw mut (*self.record).post_sync);
                        (*self.record).receipt = receipt;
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
                    unsafe { (self.ops.publish)(self.record.cast(), &self.commands) };
                    if let Some((copies, start)) = timing {
                        // SAFETY: The published receipt stays live under the lock.
                        unsafe { queue.wait(receipt) };
                        let elapsed = v3d::now_ns().wrapping_sub(start);
                        trace(|dst| {
                            write!(
                                dst,
                                "G{}x{}/c{}:{}",
                                self.width,
                                self.height,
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
    let prepare = unsafe { (*pass.cast::<Record>()).prepare_split.is_some() };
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

        let result = if ok {
            c"done".as_ptr()
        } else {
            self.error.cast_const()
        };
        // SAFETY: Even a failed final job retains the draw and buffer counts.
        // The logger consumes unsigned counts, a terminated status and a 64-bit
        // duration before any unqueued pass is released under the same lock.
        unsafe {
            let draws = (*self.record)
                .draws_done
                .wrapping_add(v3d::job_draw_count(self.job));
            (startup::state().log)(
                c"mfrp: pass %ux%u, %u draws in %u job(s), %u BOs in the last: %s (%llu us)"
                    .as_ptr(),
                self.width,
                self.height,
                draws,
                (*self.record).njobs,
                v3d::job_buffer_count(self.job),
                result,
                (*self.record).gpu_us,
            );
            if !queued {
                startup::state().pending.storage.release(self.record.cast());
            }
        }
        ok
    }
}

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
    let record = pass.cast::<Record>();
    // SAFETY: The locked pass stays live until the barrier flags are published.
    let (prepare, prior_failure) = unsafe { ((*record).prepare_split.is_some(), (*record).failed) };
    let count = if prior_failure {
        0
    } else {
        // SAFETY: Snapshot the initialized job before any callback can replace it.
        unsafe { v3d::job_draw_count((&raw const (*record).job).cast()) }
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
    unsafe { result.record(&mut (*record).failed, &mut (*record).barriers) }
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
