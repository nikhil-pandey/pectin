//! The compiler lock covers all reads of the pending queue. A wait scans
//! the original queue before removing any jobs. Native code owns the
//! atomic receipts and tickets, storage and device operations.

use super::binding_plan;
use crate::pass::targets::Color;
use crate::resources::{self, Access, Binding, Job, Store, retirement};
use crate::shadow_ffi::storage::{Cache, PassOps};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr;
use pectin_graphics_layout::{image::RASTER, transfer::Buffer};
use pectin_graphics_v3d::compiler::RenderQueue;

#[repr(C)]
struct Chunk {
    current: *const c_void,
    bindings: *const Binding,
    count: u32,
}

#[repr(C)]
struct Transfer {
    receipts: *mut [u64; 15],
    levels: u32,
    handle: u32,
}

#[repr(C)]
struct Targets {
    colors: *const [Color; 8],
    count: u32,
    sid: u32,
}

#[repr(C)]
struct Submission {
    commands: *const c_void,
    post: bool,
}

#[cfg(not(feature = "comparison"))]
#[repr(C)]
struct DamageSink {
    table: *mut pectin_graphics_compositor::compiler::Damage,
    lock: *mut c_void,
    acquire: unsafe extern "C" fn(*mut c_void),
    release: unsafe extern "C" fn(*mut c_void),
}

#[cfg(feature = "comparison")]
type Mark = unsafe extern "C" fn(u32, u32, u32, u32, u32, u32, u32);

#[repr(C)]
pub(super) struct Output {
    sid: u32,
    handle: u32,
    width: u32,
    height: u32,
    pitch: u32,
    #[cfg(feature = "comparison")]
    sink: Option<Mark>,
    #[cfg(not(feature = "comparison"))]
    sink: Option<&'static DamageSink>,
}

#[repr(C)]
struct Damage {
    job: Job,
    failed: bool,
    width: u32,
    height: u32,
    output: *const Output,
    bounds: *const [i32; 4],
    target: *const Color,
}

#[cfg(not(feature = "comparison"))]
const _: () = {
    assert!(size_of::<DamageSink>() == 32 && align_of::<DamageSink>() == 8);
    assert!(offset_of!(DamageSink, table) == 0 && offset_of!(DamageSink, lock) == 8);
    assert!(offset_of!(DamageSink, acquire) == 16 && offset_of!(DamageSink, release) == 24);
};

const _: () = {
    assert!(size_of::<Output>() == 32 && align_of::<Output>() == 8);
    assert!(offset_of!(Output, sid) == 0 && offset_of!(Output, handle) == 4);
    assert!(offset_of!(Output, width) == 8 && offset_of!(Output, height) == 12);
    assert!(offset_of!(Output, pitch) == 16 && offset_of!(Output, sink) == 24);
    assert!(size_of::<Damage>() == 56 && align_of::<Damage>() == 8);
    assert!(offset_of!(Damage, job) == 0 && offset_of!(Damage, failed) == 20);
    assert!(offset_of!(Damage, width) == 24 && offset_of!(Damage, height) == 28);
    assert!(offset_of!(Damage, output) == 32 && offset_of!(Damage, bounds) == 40);
    assert!(offset_of!(Damage, target) == 48);
};

/// # Safety
/// The recording thread lends the output slot and a disjoint first BO slot.
/// For a nonzero color count that slot holds a null or writable pass BO.
/// A production sink is an immutable process-lifetime descriptor.
// SAFETY: Unique output registration entry in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_track_output(
    slot: &mut MaybeUninit<Output>,
    output: Output,
    colors: u32,
    first: *const *mut Buffer,
) {
    let output = slot.write(output);
    if colors != 0 {
        // SAFETY: The first attachment retains its BO, if bound. Only
        // the recording thread accesses its surface ID during this call.
        unsafe {
            let target = first.read();
            if !target.is_null() && (*target).handle == output.handle {
                (*target).surface_id = output.sid;
            }
        }
    }
}

impl Output {
    /// # Safety
    /// The locked job retains its target BO when non-null.
    pub(super) unsafe fn queues(&self, job: &Job, queued: bool, target: *const Buffer) -> bool {
        let tracked = self.sink.is_some();
        let (sid, handle) = if tracked && !target.is_null() && self.sid != 0 {
            // SAFETY: Only a tracked output needs the target identifiers.
            unsafe { ((*target).surface_id, (*target).handle) }
        } else {
            (0, 0)
        };
        job.queues(queued, tracked, self.sid, self.handle, sid, handle)
    }
}

impl Damage {
    /// # Safety
    /// The locked job owns the first color slot and any bound BO.
    unsafe fn partial(self, output: &Output) -> bool {
        // SAFETY: Every job initializes its first color slot, including
        // a zeroed attachment when there is no color target.
        let target = unsafe { &*self.target };
        let bo = target.buffer();
        if bo.is_null() {
            return false;
        }
        let surface = target.surface();
        Store {
            job: self.job,
            // SAFETY: A bound attachment retains its BO through marking.
            handle: unsafe { (*bo).handle },
            offset: surface.offset,
            stride: surface.stride,
            width: surface.width,
            height: surface.height,
            pass_width: self.width,
            pass_height: self.height,
            output_handle: output.handle,
            output_pitch: output.pitch,
            output_width: output.width,
            output_height: output.height,
            store: target.stored(),
            load: target.loaded(),
            resolve: target.resolves(),
            raster: surface.tiling == RASTER,
        }
        .partial()
    }
}

#[repr(C)]
pub(crate) struct Ops {
    count: unsafe extern "C" fn() -> u32,
    server: unsafe extern "C" fn() -> bool,
    at: unsafe extern "C" fn(u32) -> *mut c_void,
    output: unsafe extern "C" fn(u32) -> u32,
    chunk: unsafe extern "C" fn(*mut c_void, *const c_void, bool) -> Chunk,
    perform: unsafe extern "C" fn(*mut c_void, retirement::Step, u64) -> u64,
    storage: &'static PassOps,
    copied: unsafe extern "C" fn(*mut c_void) -> u32,
    transfer: unsafe extern "C" fn(*mut c_void, u32) -> Transfer,
    queue: &'static RenderQueue,
    targets: unsafe extern "C" fn(*mut c_void) -> Targets,
    damage: unsafe extern "C" fn(*mut c_void) -> Damage,
    outstanding: unsafe extern "C" fn(*const c_void) -> bool,
    submission: unsafe extern "C" fn(*mut c_void) -> Submission,
}

const _: () = {
    assert!(
        size_of::<Chunk>() == 24
            && offset_of!(Chunk, bindings) == 8
            && offset_of!(Chunk, count) == 16
    );
    assert!(
        size_of::<Transfer>() == 16
            && offset_of!(Transfer, levels) == 8
            && offset_of!(Transfer, handle) == 12
    );
    assert!(size_of::<Targets>() == 16 && align_of::<Targets>() == 8);
    assert!(offset_of!(Targets, colors) == 0 && offset_of!(Targets, count) == 8);
    assert!(offset_of!(Targets, sid) == 12);
    assert!(size_of::<Submission>() == 16 && align_of::<Submission>() == 8);
    assert!(offset_of!(Submission, commands) == 0 && offset_of!(Submission, post) == 8);
    assert!(size_of::<Ops>() == 112 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, count) == 0 && offset_of!(Ops, server) == 8);
    assert!(offset_of!(Ops, at) == 16 && offset_of!(Ops, output) == 24);
    assert!(offset_of!(Ops, chunk) == 32 && offset_of!(Ops, perform) == 40);
    assert!(offset_of!(Ops, storage) == 48 && offset_of!(Ops, copied) == 56);
    assert!(offset_of!(Ops, transfer) == 64 && offset_of!(Ops, queue) == 72);
    assert!(offset_of!(Ops, targets) == 80 && offset_of!(Ops, damage) == 88);
    assert!(offset_of!(Ops, outstanding) == 96 && offset_of!(Ops, submission) == 104);
};

#[derive(Clone, Copy)]
pub(crate) struct Pending<'a>(&'a Ops);

pub(super) struct Pass<'a> {
    pending: Pending<'a>,
    context: *mut c_void,
}

impl<'a> Pending<'a> {
    /// # Safety
    /// Hold the compiler lock while using this controller. The operations
    /// must satisfy mfcs_pass.h and retain each job and its storage until
    /// release. Only retirement can remove jobs from the queue.
    pub(crate) unsafe fn locked(ops: &'a Ops) -> Self {
        Self(ops)
    }

    /// # Safety
    /// The recording pass and all its projections must remain live for
    /// the operation. Waiting can retire earlier jobs, never this pass.
    pub(super) unsafe fn recording(self, context: *mut c_void) -> Pass<'a> {
        Pass {
            pending: self,
            context,
        }
    }

    pub(crate) fn cache(self) -> Cache<'a> {
        // SAFETY: The compiler lock also covers the cache and BO pool.
        unsafe { self.0.storage.cache() }
    }

    pub(super) fn count(self) -> u32 {
        // SAFETY: The lock serializes all queue updates.
        unsafe { (self.0.count)() }
    }

    pub(super) fn queue(self) -> &'a RenderQueue {
        self.0.queue
    }

    #[cfg(not(feature = "comparison"))]
    pub(super) fn submit_shared(self) {
        // SAFETY: The compiler lock serializes the pending queue. Enter
        // without the compositor lock. Each queued pass stays live through
        // the acquire load of its receipt and the corresponding GPU wait.
        unsafe { pectin_graphics_compositor::compiler::submit() }
    }

    /// # Safety
    /// Keep this reader or retiring pass live in the locked pending queue.
    /// Only the retiring front pass may perform steps beyond receipt lookup.
    pub(crate) unsafe fn retire_step(
        self,
        context: *mut c_void,
        step: retirement::Step,
        value: u64,
    ) -> u64 {
        #[cfg(not(feature = "comparison"))]
        if matches!(step, retirement::Step::SubmitShared) {
            self.submit_shared();
            return 0;
        }
        // SAFETY: The queue owns the pass and its atomic receipt until
        // dequeue. The comparison fixture supplies its own submission hook.
        unsafe { (self.0.perform)(context, step, value) }
    }

    fn conflicts(self, index: u32, access: Access) -> bool {
        // SAFETY: All scans finish before the first retirement.
        let pass = unsafe { (self.0.at)(index) };
        let mut previous = ptr::null();
        loop {
            // SAFETY: The queued pass retains each chunk until release.
            let chunk = unsafe { (self.0.chunk)(pass, previous, false) };
            if chunk.current.is_null() {
                return false;
            }
            previous = chunk.current;
            // SAFETY: Each chunk lends its initialized wrapper prefix.
            let bindings =
                unsafe { core::slice::from_raw_parts(chunk.bindings, chunk.count as usize) };
            if access.conflicts(bindings) {
                return true;
            }
        }
    }

    pub(crate) fn wait(self, access: Access) {
        access.wait(
            self.count(),
            // SAFETY: All read-only queries precede retirement.
            |index| unsafe { (self.0.output)(index) },
            |index, access| self.conflicts(index, access),
            || self.retire(),
        );
    }

    pub(crate) fn drain(self) {
        while self.retire_if_pending() {}
    }

    pub(super) fn make_room(self) {
        // SAFETY: The native query reads the current process name.
        let limit = resources::in_flight_limit(unsafe { (self.0.server)() });
        if self.count() == limit {
            self.retire();
        }
    }

    pub(super) fn retire_if_pending(self) -> bool {
        if self.count() == 0 {
            return false;
        }
        self.retire();
        true
    }

    // Each caller has established that the queue is nonempty. The
    // controller removes the oldest pass before releasing its storage.
    fn retire(self) {
        // SAFETY: Only this retirement can remove the front entry.
        let context = unsafe { (self.0.at)(0) };
        let pass = Pass {
            pending: self,
            context,
        };
        retirement::retire(|step, value| match step {
            retirement::Step::FinishCopies => u64::from(pass.copies()),
            retirement::Step::FinishRender => {
                // SAFETY: The acquired receipt belongs to the locked front
                // pass. Its descriptor and buffers survive post-sync.
                unsafe {
                    let submission = (self.0.submission)(context);
                    self.queue()
                        .finish(submission.commands, value, submission.post)
                        .into()
                }
            }
            retirement::Step::InvalidateTargets => {
                pass.invalidate_colors();
                0
            }
            retirement::Step::MarkStore => {
                pass.mark(value != 0);
                0
            }
            // SAFETY: Every step, including dequeue, keeps the job alive.
            _ => unsafe { self.retire_step(context, step, value) },
        });
        // SAFETY: No pass storage is borrowed after the final dequeue.
        unsafe { self.0.storage.release(context) };
    }
}

impl Pass<'_> {
    pub(super) fn release_shadows(&self) {
        // SAFETY: No pending copy or reader can consume this prefix again.
        unsafe { self.pending.0.storage.release_shadows(self.context) };
    }

    pub(super) fn invalidate_colors(&self) {
        // SAFETY: The locked pass owns all bound attachments through release.
        let targets = unsafe { (self.pending.0.targets)(self.context) };
        // Read every original handle before any invalidation can release BOs.
        // Keep holes and duplicates in the same order as the pass.
        let mut handles = [None; 8];
        for (i, handle) in handles[..targets.count as usize].iter_mut().enumerate() {
            // SAFETY: All initialized color slots retain any attached BO.
            unsafe {
                let bo = (*targets.colors)[i].buffer();
                if !bo.is_null() {
                    *handle = Some((*bo).handle);
                }
            }
        }
        for handle in handles.into_iter().flatten() {
            self.pending.cache().invalidate(handle, targets.sid);
        }
    }

    pub(super) fn copies(&self) -> bool {
        let ops = self.pending.0;
        // SAFETY: The pass retains the entire initialized shadow prefix.
        let count = unsafe { (ops.copied)(self.context) };
        let mut ok = true;
        for index in 0..count {
            // SAFETY: No other access to this shadow's 15 receipt slots
            // occurs during waits or cache invalidations.
            let transfer = unsafe { (ops.transfer)(self.context, index) };
            ok &= retirement::copies(
                // SAFETY: Each shadow owns an exclusive aligned receipt array.
                unsafe { &mut *transfer.receipts },
                transfer.levels,
                // SAFETY: Wait only on a published copy receipt.
                |sequence| unsafe { ops.queue.wait(sequence) },
                || self.pending.cache().invalidate(transfer.handle, 0),
            );
        }
        ok
    }

    pub(super) fn mark(&self, ok: bool) {
        // SAFETY: The locked pass retains the output through retirement.
        let damage = unsafe { (self.pending.0.damage)(self.context) };
        // SAFETY: Copy the current output before invoking any mark hook.
        let output = unsafe { damage.output.read() };
        let Some(sink) = output.sink else { return };
        let bounds = damage.bounds;
        // SAFETY: Only a successful tracked write examines the job target.
        let bounds = if ok && !damage.failed && unsafe { damage.partial(&output) } {
            // SAFETY: Only a partial store supplies initialized bounds.
            unsafe { bounds.read() }.map(|coordinate| coordinate as u32)
        } else {
            [0; 4]
        };
        #[cfg(feature = "comparison")]
        // SAFETY: The fixture retains its mark callback for the entire pass.
        unsafe {
            let [x0, y0, x1, y1] = bounds;
            sink(output.sid, output.width, output.height, x0, y0, x1, y1);
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The native lock grants exclusive access to the
        // initialized table. The borrow ends before releasing that lock.
        unsafe {
            (sink.acquire)(sink.lock);
            (*sink.table).region(output.sid, [output.width, output.height], bounds);
            (sink.release)(sink.lock);
        }
    }

    // Snapshot one immutable chunk before a wait can retire an earlier
    // pass. Duplicate handles and original traversal order are significant.
    pub(super) fn bindings<T>(
        &self,
        waits: bool,
        plan: impl Fn(&Binding) -> Option<T>,
        mut apply: impl FnMut(T) -> bool,
    ) -> bool {
        let mut previous = ptr::null();
        let mut values = [const { MaybeUninit::<T>::uninit() }; 128];
        loop {
            // SAFETY: The locked pass retains every wrapper chunk even
            // across waits. Null selects the first chunk in each traversal.
            let chunk = unsafe { (self.pending.0.chunk)(self.context, previous, waits) };
            if chunk.current.is_null() {
                return true;
            }
            previous = chunk.current;
            // SAFETY: Each chunk has at most RP_CHUNK_CAPACITY initialized
            // wrappers. The stack array is disjoint from native storage.
            let count =
                unsafe { binding_plan(chunk.bindings, chunk.count, values.as_mut_ptr(), &plan) };
            for value in &mut values[..count as usize] {
                // SAFETY: binding_plan initialized exactly this prefix.
                if !apply(unsafe { value.assume_init_read() }) {
                    return false;
                }
            }
        }
    }
}
/// # Safety
/// Enter with the compiler lock and the queue described by Pending::locked.
/// A non-null ticket remains live until all of its jobs finish.
// SAFETY: Sole production drain entry in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pending_drain(ops: &Ops, ticket: *const c_void) {
    // SAFETY: The caller retains the queue under the compiler lock.
    let pending = unsafe { Pending::locked(ops) };
    while pending.count() != 0 {
        // SAFETY: Read the live ticket only while the queue has jobs.
        if !ticket.is_null() && !unsafe { (ops.outstanding)(ticket) } {
            break;
        }
        pending.retire();
    }
}

/// # Safety
/// Enter with the compiler lock and the queue described by Pending::locked.
// SAFETY: Sole production storage wait entry in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pending_wait(ops: &Ops, access: Access) {
    // SAFETY: The caller retains the queue and all wrapper chunks.
    unsafe { Pending::locked(ops) }.wait(access);
}

/// # Safety
/// Enter with the compiler lock and the queue described by Pending::locked.
// SAFETY: Sole production idle query in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pending_idle(ops: &Ops, handle: u32) -> bool {
    // SAFETY: No removals or wrapper mutations occur during this scan.
    let pending = unsafe { Pending::locked(ops) };
    Access::idle(handle, pending.count(), |index, access| {
        pending.conflicts(index, access)
    })
}
