//! Submission, completion and continuation under the compiler lock.
//! Native state remains opaque. Each projection observes the current pass
//! after all earlier waits, preparation, copies and publication callbacks.

use super::{Pass, Target, pending, read_visibility};
use crate::pass::{
    self,
    targets::{self, Aspect, Color, Surface},
};
use crate::resources::{self, Binding, FinishStep, Job, Step, retirement::InputWait};
use crate::shadow_ffi::{
    self, CopyOps,
    storage::{Invalidation, Mip},
};
use core::ffi::c_void;
use core::mem::offset_of;

#[repr(C)]
struct Cursor {
    copied: *mut u32,
    count: u32,
}

#[repr(C)]
struct Share {
    surface: bool,
    callback: bool,
    writes_memory: bool,
    failed: bool,
}

#[repr(C)]
struct Queue {
    job: Job,
    sid: u32,
    handle: u32,
    target_sid: u32,
    target_handle: u32,
    tracked: bool,
    ticket: bool,
    queued_compute: bool,
}

#[repr(C)]
struct Trace {
    begin: unsafe extern "C" fn(*mut c_void) -> bool,
    start: unsafe extern "C" fn(*mut c_void),
    end: unsafe extern "C" fn(*mut c_void, bool),
}

#[repr(C)]
struct Preserve {
    plan: Pass,
    count: u32,
    colors: *mut [Color; 8],
    next: *mut [Aspect; 2],
}

#[repr(C)]
struct Colors {
    job: Job,
    root: bool,
    failed: bool,
    targets: *const [Color; 8],
}

#[repr(C)]
struct Depth {
    store: u8,
    scratch: u8,
    same: bool,
}

#[repr(C)]
struct Visibility {
    modes: *const [u8; pass::COUNTERS],
    gpu: *const [u8; pass::COUNTER_BYTES],
    results: *mut u8,
    add: bool,
    ok: bool,
}

#[repr(C)]
pub(super) struct Ops {
    perform: unsafe extern "C" fn(*mut c_void, FinishStep) -> bool,
    submit: unsafe extern "C" fn(*mut c_void, Step) -> bool,
    cursor: unsafe extern "C" fn(*mut c_void) -> Cursor,
    copies: &'static CopyOps,
    share: unsafe extern "C" fn(*mut c_void) -> Share,
    queue: unsafe extern "C" fn(*mut c_void) -> Queue,
    pending: &'static pending::Ops,
    recording: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    wait: unsafe extern "C" fn(InputWait) -> bool,
    note: unsafe extern "C" fn(*mut c_void, u32),
    publish: unsafe extern "C" fn(*mut c_void),
    preserve: unsafe extern "C" fn(*mut c_void) -> Preserve,
    allocate: unsafe extern "C" fn(*mut c_void, u32, u32, &Target, &mut Surface) -> bool,
    install: unsafe extern "C" fn(*mut c_void, Option<&[Aspect; 2]>),
    colors: unsafe extern "C" fn(*mut c_void) -> Colors,
    mip: unsafe extern "C" fn(*mut c_void, u32) -> Mip,
    restart: unsafe extern "C" fn(*mut c_void, &[Color; 8]) -> bool,
    depth: unsafe extern "C" fn(*mut c_void) -> Depth,
    target: unsafe extern "C" fn(*mut c_void, u32, bool) -> Invalidation,
    visibility: unsafe extern "C" fn(*mut c_void, u32) -> Visibility,
    trace: Option<&'static Trace>,
}

const _: () = {
    assert!(size_of::<Cursor>() == 16 && offset_of!(Cursor, count) == 8);
    assert!(size_of::<Share>() == 4 && offset_of!(Share, writes_memory) == 2);
    assert!(size_of::<Queue>() == 40 && offset_of!(Queue, sid) == 20);
    assert!(offset_of!(Queue, target_sid) == 28 && offset_of!(Queue, tracked) == 36);
    assert!(
        size_of::<Trace>() == 24 && offset_of!(Trace, start) == 8 && offset_of!(Trace, end) == 16
    );
    assert!(size_of::<Preserve>() == 48 && offset_of!(Preserve, count) == 24);
    assert!(offset_of!(Preserve, colors) == 32 && offset_of!(Preserve, next) == 40);
    assert!(
        size_of::<Colors>() == 32
            && offset_of!(Colors, root) == 20
            && offset_of!(Colors, targets) == 24
    );
    assert!(size_of::<Depth>() == 3 && offset_of!(Depth, same) == 2);
    assert!(size_of::<Visibility>() == 32 && offset_of!(Visibility, gpu) == 8);
    assert!(offset_of!(Visibility, results) == 16 && offset_of!(Visibility, add) == 24);
    assert!(size_of::<Ops>() == 168 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, perform) == 0 && offset_of!(Ops, submit) == 8);
    assert!(offset_of!(Ops, cursor) == 16 && offset_of!(Ops, copies) == 24);
    assert!(offset_of!(Ops, share) == 32 && offset_of!(Ops, queue) == 40);
    assert!(offset_of!(Ops, pending) == 48 && offset_of!(Ops, recording) == 56);
    assert!(offset_of!(Ops, wait) == 64 && offset_of!(Ops, note) == 72);
    assert!(offset_of!(Ops, publish) == 80 && offset_of!(Ops, preserve) == 88);
    assert!(offset_of!(Ops, allocate) == 96 && offset_of!(Ops, install) == 104);
    assert!(offset_of!(Ops, colors) == 112 && offset_of!(Ops, mip) == 120);
    assert!(offset_of!(Ops, restart) == 128 && offset_of!(Ops, depth) == 136);
    assert!(offset_of!(Ops, target) == 144 && offset_of!(Ops, visibility) == 152);
    assert!(offset_of!(Ops, trace) == 160);
};

pub(super) struct Native<'a> {
    context: *mut c_void,
    ops: &'a Ops,
    pending: pending::Pending<'a>,
    pass: pending::Pass<'a>,
}

impl<'a> Native<'a> {
    /// # Safety
    /// All operations require a live locked completion context satisfying
    /// mfcs_pass.h and mfcs_shadow.h. Keep the pass, any split preparation,
    /// and the final root alive through every synchronous, non-unwinding call.
    pub(super) unsafe fn new(context: *mut c_void, ops: &'a Ops) -> Self {
        // SAFETY: The recording pass outlives each wait on earlier jobs.
        let pending = unsafe { pending::Pending::locked(ops.pending) };
        // SAFETY: The native context owns this recording throughout completion.
        let pass = unsafe { pending.recording((ops.recording)(context)) };
        Self {
            context,
            ops,
            pending,
            pass,
        }
    }

    pub(super) fn split(&self, prepare: bool) -> bool {
        resources::split(prepare, |step| self.step(step))
    }

    fn perform(&self, step: FinishStep) -> bool {
        // SAFETY: Each native action runs without outstanding pass borrows.
        unsafe { (self.ops.perform)(self.context, step) }
    }

    pub(super) fn copy(&self) -> bool {
        // SAFETY: The caller lends the current copied cursor exclusively.
        // Only older passes can retire while this pass's slots are pinned.
        unsafe {
            let cursor = (self.ops.cursor)(self.context);
            shadow_ffi::copy_shadows(
                &mut *cursor.copied,
                cursor.count,
                self.context,
                self.ops.copies,
                self.pending,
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
                        let best = self.pending.cache().best(layout.bytes);
                        // SAFETY: The allocator owns separate scratch slots. The
                        // output is a reborrow of just this selected aspect.
                        unsafe { (self.ops.allocate)(self.context, index, best, layout, surface) }
                    });
            // SAFETY: The encoder copies the pair before returning. A null
            // pair only reports the failure, retaining any allocated BOs.
            unsafe { (self.ops.install)(self.context, ok.then_some(&intermediate)) };
            if !ok {
                return false;
            }
        }
        // SAFETY: The job's eight targets remain live through aspect setup.
        targets::preserve_colors(unsafe { &mut *state.colors }, state.count);
        true
    }

    fn visibility(&self) -> bool {
        for index in 0..pass::MAX_COUNTERS / pass::COUNTERS {
            // SAFETY: Each query synchronizes an allocated counter BO before
            // publishing its mapping. Absent and unmapped BOs return null.
            let block = unsafe { (self.ops.visibility)(self.context, index as u32) };
            if !block.ok {
                return false;
            }
            if !block.gpu.is_null() {
                // SAFETY: Each mapped block supplies a full mode array and
                // initialized BO. Only active result slots require storage.
                unsafe { read_visibility(&*block.modes, &*block.gpu, block.results, block.add) }
            }
        }
        true
    }

    fn step(&self, step: FinishStep) -> bool {
        use FinishStep::*;
        match step {
            PreserveTargets => self.preserve() && self.perform(step),
            Drain => {
                self.pending.drain();
                true
            }
            CopyShadows => self.copy() && self.perform(step),
            TryShare => {
                // SAFETY: Inspect the current sharing hooks only after copies.
                let s = unsafe { (self.ops.share)(self.context) };
                resources::can_share(s.surface, s.callback, s.writes_memory, s.failed)
                    && self.submit(true)
            }
            // These two native actions format their respective errors.
            Submit => self.submit(false) || self.perform(step),
            Visibility => self.visibility() || self.perform(step),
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
                let mask = resources::invalidate_aspects(d.store, d.scratch, d.same);
                for index in 0..2 {
                    if mask & (1 << index) != 0 {
                        // SAFETY: Only stored, non-scratch surfaces are selected.
                        let target = unsafe { (self.ops.target)(self.context, index, true) };
                        self.pending.cache().invalidate(target.handle, target.sid);
                    }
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
                            let target = unsafe { (self.ops.target)(self.context, index, false) };
                            cache.invalidate(target.handle, target.sid);
                        }
                    }
                }
                true
            }
            Restart => {
                self.perform(step);
                // SAFETY: Destruction releases the previous job only. Copy
                // the retained pass targets before applying load actions.
                let state = unsafe { (self.ops.colors)(self.context) };
                // SAFETY: The pass's complete color array is initialized.
                let mut colors = unsafe { *state.targets };
                targets::load_colors(&mut colors, state.job.targets, state.job.jobs);
                // SAFETY: The new job copies all selected targets in this call.
                unsafe { (self.ops.restart)(self.context, &colors) }
            }
            _ => self.perform(step),
        }
    }

    pub(super) fn submit(&self, share: bool) -> bool {
        resources::submit(share, |step| {
            // SAFETY: The job and its native command storage remain live
            // across submission, publication and any synchronous wait.
            let perform = |step| unsafe { (self.ops.submit)(self.context, step) };
            match step {
                Step::CanQueue => {
                    // SAFETY: Sample the live job and tracked output together.
                    let q = unsafe { (self.ops.queue)(self.context) };
                    q.job.queues(
                        resources::pass_queues(q.ticket, q.queued_compute),
                        q.tracked,
                        q.sid,
                        q.handle,
                        q.target_sid,
                        q.target_handle,
                    )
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
                    !input.writer || unsafe { (self.ops.wait)(input) }
                }),
                Step::SubmitAsync => {
                    if let Some(trace) = self.ops.trace {
                        // SAFETY: The diagnostic timer belongs to this submission.
                        if unsafe { (trace.begin)(self.context) } {
                            self.pending.drain();
                            // SAFETY: Only the copies are timed after draining.
                            unsafe { (trace.start)(self.context) };
                            let ok = self.pass.copies();
                            // SAFETY: A failed copy marks the ticket before submit.
                            unsafe { (trace.end)(self.context, ok) };
                        }
                    }
                    if !perform(step) {
                        return false;
                    }
                    self.pass.bindings(false, Binding::write_handle, |handle| {
                        // SAFETY: The successful submission owns its receipt.
                        unsafe { (self.ops.note)(self.context, handle) };
                        true
                    });
                    // SAFETY: All writes are now recorded. Publish once.
                    unsafe { (self.ops.publish)(self.context) };
                    true
                }
                _ => perform(step),
            }
        })
    }
}

/// # Safety
/// Supply a locked job as for Native::new, including a live root for mip.
// SAFETY: Sole production completion entry in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_complete_pass(mip: bool, context: *mut c_void, ops: &Ops) -> bool {
    // SAFETY: Native state is retained through the final timing record.
    let job = unsafe { Native::new(context, ops) };
    resources::finish(mip, |step| job.step(step))
}

/// # Safety
/// Supply a locked job as for Native::new. The mirror callback is required
/// only for a nonempty split with prepare enabled.
// SAFETY: Sole production barrier entry in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_complete_barrier(
    failed: bool,
    draws: u32,
    prepare: bool,
    context: *mut c_void,
    ops: &Ops,
) -> resources::Barrier {
    // SAFETY: The barrier holds the lock through any split and restart.
    let job = unsafe { Native::new(context, ops) };
    resources::barrier(failed, draws, prepare, |step| job.step(step))
}
