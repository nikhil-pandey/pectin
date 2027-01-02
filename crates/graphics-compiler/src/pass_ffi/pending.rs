//! The compiler lock covers all reads of the pending queue. A wait scans
//! the original queue before removing any jobs. The compositor can publish
//! a shared receipt while the compiler is holding its own lock.

pub(crate) mod tickets;

use super::{binding_plan, record::Record};
use crate::compiler_ffi::startup;
use crate::pass::targets::Color;
use crate::resources::{self, Access, Binding, Job, Store, retirement};
use crate::shadow_ffi::storage::{Cache, PassOps};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr;
use core::sync::atomic::{
    AtomicU32, AtomicU64,
    Ordering::{Acquire, SeqCst},
};
use pectin_graphics_layout::{image::RASTER, transfer::Buffer};
use pectin_graphics_v3d::compiler::RenderQueue;

#[repr(C)]
struct Chunk {
    current: *const c_void,
    bindings: *const Binding,
    count: u32,
}

#[repr(C)]
struct Targets {
    colors: *const [Color; 8],
    count: u32,
    sid: u32,
}

#[cfg(not(native_mip_cache))]
#[repr(C)]
struct DamageSink {
    table: *mut pectin_graphics_compositor::compiler::Damage,
    lock: *mut c_void,
    acquire: unsafe extern "C" fn(*mut c_void),
    release: unsafe extern "C" fn(*mut c_void),
}

#[cfg(native_mip_cache)]
type DamageSink = [usize; 4];

#[repr(C)]
pub(super) struct Output {
    pub(super) sid: u32,
    handle: u32,
    width: u32,
    height: u32,
    pitch: u32,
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

#[cfg(not(native_mip_cache))]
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
/// The recording thread owns the pass and any bound first BO. The damage
/// descriptor and its table must stay live through the last queued render.
pub(super) unsafe fn track_output(pass: *mut c_void, output: Output) {
    let pass = pass.cast::<Record>();
    // SAFETY: The caller owns the output slot and attached BO exclusively.
    unsafe {
        (*pass).output = output;
        if (*pass).nrt != 0 {
            let target = (*pass).rts[0].surf.bo;
            if !target.is_null() && (*target).handle == (*pass).output.handle {
                (*target).surface_id = (*pass).output.sid;
            }
        }
    }
}

// SAFETY: Metal passes the checked mfrp_output record by value.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_track_output(pass: *mut c_void, output: Output) {
    // SAFETY: The encoder retains the target and damage sink.
    unsafe { track_output(pass, output) };
}

/// # Safety
/// The encoder exclusively owns this pass and retains the optional surface
/// through submission to the compositor.
pub(crate) unsafe fn share(pass: *mut c_void, surface: *const c_void) {
    // SAFETY: A live recording owns the unsubmitted surface slot.
    unsafe { (*pass.cast::<Record>()).share = surface };
}

// SAFETY: Metal lends the pass and optional surface declared in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_pass_share(pass: *mut c_void, surface: *const c_void) {
    // SAFETY: The encoder holds both pointers through registration.
    unsafe { share(pass, surface) };
}

impl Output {
    #[cfg(native_mip_cache)]
    pub(super) fn scripted(sid: u32, handle: u32) -> Self {
        // The C pass only retains this non-null token. Damage is recorded in Rust.
        static TRACKED: DamageSink = [0; 4];
        Self {
            sid,
            handle,
            width: 64,
            height: 32,
            pitch: 256,
            sink: Some(&TRACKED),
        }
    }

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
        let bo = target.surf.bo;
        if bo.is_null() {
            return false;
        }
        let surface = &target.surf;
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
    count: &'static AtomicU32,
    server: unsafe extern "C" fn() -> bool,
    slots: *mut [*mut Record; 15],
    chunk: unsafe extern "C" fn(*mut c_void, *const c_void, bool) -> Chunk,
    pub(super) storage: &'static PassOps,
    queue: &'static RenderQueue,
    targets: unsafe extern "C" fn(*mut c_void) -> Targets,
    damage: unsafe extern "C" fn(*mut c_void) -> Damage,
    diagnostics: bool,
}

const _: () = {
    assert!(
        size_of::<Chunk>() == 24
            && offset_of!(Chunk, bindings) == 8
            && offset_of!(Chunk, count) == 16
    );
    assert!(size_of::<Targets>() == 16 && align_of::<Targets>() == 8);
    assert!(offset_of!(Targets, colors) == 0 && offset_of!(Targets, count) == 8);
    assert!(offset_of!(Targets, sid) == 12);
    assert!(size_of::<Ops>() == 72 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, count) == 0 && offset_of!(Ops, server) == 8);
    assert!(offset_of!(Ops, slots) == 16 && offset_of!(Ops, chunk) == 24);
    assert!(offset_of!(Ops, storage) == 32 && offset_of!(Ops, queue) == 40);
    assert!(offset_of!(Ops, targets) == 48 && offset_of!(Ops, damage) == 56);
    assert!(offset_of!(Ops, diagnostics) == 64);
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

    pub(crate) fn count(self) -> u32 {
        self.0.count.load(SeqCst)
    }

    pub(super) fn diagnostics(self) -> bool {
        self.0.diagnostics
    }

    /// # Safety
    /// Supply an index within the active prefix and finish using the
    /// returned pointer before a wait can retire it.
    unsafe fn at(self, index: u32) -> *mut Record {
        // SAFETY: The compiler lock keeps the selected slot live.
        unsafe { (*self.0.slots)[index as usize] }
    }

    /// # Safety
    /// Hold the queue and scan the current prefix before any storage
    /// wait. The compositor publishes its receipt independently.
    pub(crate) unsafe fn reader(
        self,
        index: u32,
    ) -> ((*mut c_void, *const crate::shadow_ffi::Render), u32) {
        // SAFETY: A pending pass retains its shadows until retirement.
        // Only an unpublished reader needs its active prefix inspected.
        unsafe {
            let pass = self.at(index);
            let count = if receipt(pass) == 0 {
                (*pass).nshadow
            } else {
                0
            };
            ((pass.cast(), (&raw const (*pass).shadow).cast()), count)
        }
    }

    pub(crate) fn queue(self) -> &'a RenderQueue {
        self.0.queue
    }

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
        let pass = context.cast::<Record>();
        // SAFETY: Retirement holds the compiler lock with a live pass,
        // client and ticket. Only the front pass is removed or marked.
        unsafe {
            match step {
                retirement::Step::LoadReceipt => return receipt(pass),
                retirement::Step::SubmitShared => self.submit_shared(),
                retirement::Step::ClearFault => self.queue().clear_fault(),
                retirement::Step::ReadFault => return self.queue().last_fault().into(),
                retirement::Step::FailTicket => (*(*pass).ticket).fail(value as u32),
                retirement::Step::Dequeue => self.dequeue(pass),
                _ => unreachable!("handled by the retiring pass"),
            }
        }
        0
    }

    fn conflicts(self, index: u32, access: Access) -> bool {
        // SAFETY: All scans finish before the first retirement.
        let pass = unsafe { self.at(index).cast() };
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
            |index| unsafe { (*self.at(index)).output.sid },
            |index, access| self.conflicts(index, access),
            || self.retire(),
        );
    }

    pub(crate) fn drain(self) {
        while self.retire_if_pending() {}
    }

    pub(super) fn window_server(self) -> bool {
        // SAFETY: The native query reads the current process name.
        unsafe { (self.0.server)() }
    }

    pub(super) fn make_room(self) {
        let limit = resources::in_flight_limit(self.window_server());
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
        let record = unsafe { self.at(0) };
        let context = record.cast();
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
                    self.queue()
                        .finish(
                            (&raw const (*record).submitted).cast(),
                            value,
                            (*record).post_sync,
                        )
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
                let bo = (*targets.colors)[i].surf.bo;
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
        // SAFETY: The locked recording or retiring pass retains every
        // completed copy through receipt checks and cache invalidations.
        unsafe { (self.pending.0.storage.shadows)(self.context).finish(self.pending) }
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
        #[cfg(native_mip_cache)]
        {
            let _ = sink;
            super::mip_cache::mark(output.sid, output.width, output.height, bounds);
        }
        #[cfg(not(native_mip_cache))]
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
/// The pass stays in the locked queue with its eight-byte-aligned receipt
/// slot. All accesses to a shared receipt are atomic after publication.
unsafe fn receipt(pass: *mut Record) -> u64 {
    // SAFETY: The compositor publishes this same slot with release ordering.
    unsafe { AtomicU64::from_ptr(&raw mut (*pass).receipt).load(Acquire) }
}
