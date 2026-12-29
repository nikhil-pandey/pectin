//! Pipeline ownership across creation, sharing and background compilation.
//! The registry protects creator lookup. The pipeline lock protects counts.
//! Neither lock is held while publishing a job or draining GPU work.

use super::{
    Constants, Descriptor, OwnedKey, deferred_names, release_key, share_deferred, share_key,
};
use crate::pass_ffi::pending::{self, Pending};
use crate::render::{
    ColorPlan, Samples,
    templates::{Create, Names},
};
use crate::schedule::{self, Action, ReferenceEvent, References, Translation, Variant};
use crate::schedule_ffi::{Job, Queue};
use core::ffi::c_void;
use core::mem::offset_of;
use core::ptr::{self, NonNull};

type Pipeline = *mut c_void;

#[repr(C)]
struct Settings {
    setting: i32,
    configured: u32,
}

#[repr(C)]
struct Jobs {
    queue: *mut Queue,
    threads: *mut u32,
    lock: unsafe extern "C" fn() -> u32,
    unlock: unsafe extern "C" fn(bool),
    settings: unsafe extern "C" fn() -> Settings,
    active: unsafe extern "C" fn() -> i32,
    start: unsafe extern "C" fn() -> bool,
    allocate: unsafe extern "C" fn(Pipeline) -> *mut Job,
    variant: unsafe extern "C" fn(*mut Job, *const c_void) -> bool,
    mark: unsafe extern "C" fn(Pipeline),
    log: unsafe extern "C" fn(Pipeline, bool),
    free: unsafe extern "C" fn(*mut Job),
    lock_cancel: unsafe extern "C" fn(*mut Job, *mut Translation) -> Variant,
    finish_cancel: unsafe extern "C" fn(*mut Job, Action),
    lock_refs: unsafe extern "C" fn(Pipeline, *mut Translation) -> *mut References,
    unlock_refs: unsafe extern "C" fn(Pipeline),
}

#[repr(C)]
struct Ops {
    jobs: &'static Jobs,
    pending: &'static pending::Ops,
    lock_registry: unsafe extern "C" fn() -> Pipeline,
    unlock_registry: unsafe extern "C" fn(),
    unlink: unsafe extern "C" fn(Pipeline),
    lock_device: unsafe extern "C" fn(Pipeline) -> *mut c_void,
    drop_variant: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    drop_stages: unsafe extern "C" fn(Pipeline) -> OwnedKey,
    finish: unsafe extern "C" fn(Pipeline),
}

#[repr(C)]
struct Fresh {
    pipeline: Pipeline,
    refs: *mut References,
    names: *mut Names,
    tables: *mut [Constants; 2],
}

#[repr(C)]
struct Creation {
    lifetime: &'static Ops,
    apply: unsafe extern "C" fn(*mut c_void, Create, &Samples, Option<&ColorPlan>) -> bool,
    fresh: unsafe extern "C" fn(*mut c_void) -> Fresh,
    reserve: unsafe extern "C" fn(*mut c_void, bool) -> *mut Descriptor,
    next: unsafe extern "C" fn(*mut Pipeline) -> *const OwnedKey,
    insert: unsafe extern "C" fn(Pipeline, OwnedKey),
}

const _: () = {
    assert!(size_of::<Settings>() == 8 && offset_of!(Settings, configured) == 4);
    assert!(size_of::<Jobs>() == 128 && align_of::<Jobs>() == 8);
    assert!(offset_of!(Jobs, queue) == 0 && offset_of!(Jobs, threads) == 8);
    assert!(offset_of!(Jobs, lock) == 16 && offset_of!(Jobs, unlock) == 24);
    assert!(offset_of!(Jobs, settings) == 32 && offset_of!(Jobs, active) == 40);
    assert!(offset_of!(Jobs, start) == 48 && offset_of!(Jobs, allocate) == 56);
    assert!(offset_of!(Jobs, variant) == 64 && offset_of!(Jobs, mark) == 72);
    assert!(offset_of!(Jobs, log) == 80 && offset_of!(Jobs, free) == 88);
    assert!(offset_of!(Jobs, lock_cancel) == 96 && offset_of!(Jobs, finish_cancel) == 104);
    assert!(offset_of!(Jobs, lock_refs) == 112 && offset_of!(Jobs, unlock_refs) == 120);
    assert!(size_of::<Ops>() == 72 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, jobs) == 0 && offset_of!(Ops, pending) == 8);
    assert!(offset_of!(Ops, lock_registry) == 16 && offset_of!(Ops, unlock_registry) == 24);
    assert!(offset_of!(Ops, unlink) == 32 && offset_of!(Ops, lock_device) == 40);
    assert!(offset_of!(Ops, drop_variant) == 48 && offset_of!(Ops, drop_stages) == 56);
    assert!(offset_of!(Ops, finish) == 64);
    assert!(size_of::<Fresh>() == 32 && align_of::<Fresh>() == 8);
    assert!(offset_of!(Fresh, pipeline) == 0 && offset_of!(Fresh, refs) == 8);
    assert!(offset_of!(Fresh, names) == 16 && offset_of!(Fresh, tables) == 24);
    assert!(size_of::<Creation>() == 48 && align_of::<Creation>() == 8);
    assert!(offset_of!(Creation, lifetime) == 0 && offset_of!(Creation, apply) == 8);
    assert!(offset_of!(Creation, fresh) == 16 && offset_of!(Creation, reserve) == 24);
    assert!(offset_of!(Creation, next) == 32 && offset_of!(Creation, insert) == 40);
};

impl Ops {
    /// # Safety
    /// The caller holds a live reference or the registry lock. The lock
    /// callback returns this pipeline's exclusive, initialized reference counts.
    unsafe fn update(&self, pipeline: Pipeline, event: ReferenceEvent) -> References {
        // SAFETY: No pointer or borrow into the pipeline survives unlock.
        unsafe {
            let refs = (self.jobs.lock_refs)(pipeline, ptr::null_mut());
            let next = (*refs).update(event);
            *refs = next;
            (self.jobs.unlock_refs)(pipeline);
            next
        }
    }

    /// # Safety
    /// Consume an unpublished pipeline or the sole remaining owner after
    /// removing it from the registry and finishing all background jobs.
    unsafe fn destroy(&self, pipeline: Pipeline) {
        // SAFETY: The native device lock protects the pending queue and
        // keeps variant storage alive while older GPU work finishes.
        let mut variant = unsafe { (self.lock_device)(pipeline) };
        if !variant.is_null() {
            // SAFETY: The same lock covers the queue through final release.
            unsafe { Pending::locked(self.pending) }.drain();
        }
        while !variant.is_null() {
            // SAFETY: The native destructor saves the next link before freeing.
            variant = unsafe { (self.drop_variant)(variant) };
        }
        // SAFETY: No readers remain. Release native templates and descriptor,
        // then the registry key, mutexes and pipeline before unlocking.
        unsafe {
            release_key((self.drop_stages)(pipeline));
            (self.finish)(pipeline);
        }
    }

    /// # Safety
    /// Consume one pipeline reference outside the registry and queue locks.
    unsafe fn release(&self, pipeline: Pipeline) {
        // SAFETY: Only the owner of the last reference may destroy the pipeline.
        if unsafe { self.update(pipeline, ReferenceEvent::Release) }.total == 0 {
            // SAFETY: The registry and all jobs have let go of the pipeline.
            unsafe { self.destroy(pipeline) };
        }
    }
}

impl Jobs {
    /// # Safety
    /// Retain a live pipeline throughout. A non-null key is immutable and
    /// complete. The job allocator returns a new zero-linked node or null.
    unsafe fn enqueue(&self, pipeline: Pipeline, key: *const c_void) {
        use schedule::QueueStep::*;
        // SAFETY: Allocation happens before acquiring the pipeline lock.
        let job = unsafe { (self.allocate)(pipeline) };
        if job.is_null() {
            return;
        }
        let mut translation = Translation::Done;
        // SAFETY: The lock pins the reference counts through Retain.
        let refs = unsafe { (self.lock_refs)(pipeline, &mut translation) };
        // SAFETY: Only the locked counts are read before scheduling.
        let destroyed = unsafe { (*refs).destroyed };
        let variant = !key.is_null();
        schedule::queue_job(variant, translation, destroyed, |step| {
            match step {
                // SAFETY: Only a variant request has a key. Copy it under lock.
                CreateVariant => return unsafe { (self.variant)(job, key) },
                // SAFETY: The pipeline is still locked and translation is pending.
                MarkTranslation => unsafe { (self.mark)(pipeline) },
                // SAFETY: The fresh job takes its own reference before unlock.
                Retain => unsafe { *refs = (*refs).update(ReferenceEvent::Queue) },
                // SAFETY: Each accepted or rejected request unlocks once.
                Unlock => unsafe { (self.unlock_refs)(pipeline) },
                Publish => {
                    // SAFETY: The retained job transfers to the queue. A worker
                    // can free it immediately upon unlocking the queue.
                    if unsafe { self.publish(job) } {
                        // SAFETY: The caller still retains its own pipeline reference.
                        unsafe { (self.log)(pipeline, variant) };
                    }
                }
                // SAFETY: A rejected node was never published or retained.
                Discard => unsafe { (self.free)(job) },
            }
            true
        });
    }
    /// # Safety
    /// Transfer a fresh retained node. Lock protects the initialized queue
    /// and both worker counts. New workers must acquire it before popping.
    unsafe fn publish(&self, job: *mut Job) -> bool {
        // SAFETY: The queue lock is held until the signal below.
        let idle = unsafe { (self.lock)() };
        // SAFETY: The detached job and all queue nodes are disjoint.
        unsafe { (*self.queue).push(job) };
        let none = schedule::assign_worker(
            // SAFETY: The callbacks never access the locked thread count.
            unsafe { &mut *self.threads },
            idle,
            || {
                // SAFETY: Read the setting only if there is no idle worker.
                let config = unsafe { (self.settings)() };
                schedule::thread_limit(config.setting, config.configured, || {
                    // SAFETY: The native CPU query borrows no queue state.
                    unsafe { (self.active)() }
                })
            },
            // SAFETY: The new thread must wait for the queue lock.
            || unsafe { (self.start)() },
        );
        // SAFETY: Signal under the lock even if the start attempt failed.
        unsafe { (self.unlock)(true) };
        none
    }
}

impl Creation {
    /// # Safety
    /// Consume one unpublished initialized pipeline. Retain the unlinked
    /// descriptor, stage names and constant arrays throughout lookup.
    unsafe fn deferred(&self, context: *mut c_void, d: &Descriptor, fresh: &Fresh) -> Pipeline {
        let ops = self.lifetime;
        // SAFETY: Both stages are live and their names are terminated.
        let key = unsafe { share_key(d, false) };
        // SAFETY: The newly allocated pipeline exclusively owns both names.
        let valid = !key.bytes.is_null() && unsafe { deferred_names(d, &mut *fresh.names) };
        // SAFETY: Reserve allocates only after key and name preparation.
        // On failure it publishes the same native allocation diagnostic.
        let out = unsafe { (self.reserve)(context, valid) };
        let mut existing = ptr::null_mut();
        if !out.is_null() {
            // SAFETY: The registry lock pins every candidate and its key.
            // Only the fresh, disjoint descriptor and tables can be written.
            existing = unsafe {
                share_deferred(
                    (ops.lock_registry)(),
                    &key,
                    self.next,
                    d,
                    out,
                    &*fresh.names,
                    &mut *fresh.tables,
                )
            };
            if existing.is_null() {
                // SAFETY: Publish all initialized state and transfer the key
                // before exposing this pipeline to any other creator.
                unsafe {
                    (self.insert)(fresh.pipeline, key);
                    (ops.unlock_registry)();
                    ops.jobs.enqueue(fresh.pipeline, ptr::null());
                }
                return fresh.pipeline;
            }
            // SAFETY: Retain a match before another creator can unlink it.
            unsafe {
                ops.update(existing, ReferenceEvent::Share);
                (ops.unlock_registry)();
            }
        }
        // SAFETY: The fresh pipeline and local key were never published.
        unsafe {
            release_key(key);
            ops.destroy(fresh.pipeline);
        }
        existing
    }
}

/// # Safety
/// Supply a live immutable descriptor and exclusive creation context.
/// All operations obey mfcs_render.h, including callback and lock lifetimes.
/// Successful allocation publishes the fresh fields to this call alone.
// SAFETY: Sole production creation entry in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_create(
    d: &Descriptor,
    context: *mut c_void,
    ops: &Creation,
) -> Pipeline {
    let mut pipeline = ptr::null_mut();
    let ok = d.stages().create(
        &d.state,
        d.defer_translation != 0,
        |step, samples, colors| {
            if matches!(step, Create::Defer) {
                // SAFETY: Only a successful allocation and validation reach
                // deferred creation. This consumes even a rejected pipeline.
                pipeline = unsafe { ops.deferred(context, d, &(ops.fresh)(context)) };
                return !pipeline.is_null();
            }
            let allocate = matches!(step, Create::Allocate);
            let destroy = matches!(step, Create::Destroy);
            // SAFETY: Samples and optional color plan are immutable during this
            // synchronous callback. Destroy logs the diagnostic before teardown.
            let ok = unsafe { (ops.apply)(context, step, samples, colors) };
            if allocate && ok {
                // SAFETY: The callback supplied an exclusive zeroed pipeline.
                let fields = unsafe { (ops.fresh)(context) };
                // SAFETY: No other thread can access this unpublished record.
                unsafe { *fields.refs = References::default().update(ReferenceEvent::Create) };
                pipeline = fields.pipeline;
            } else if destroy {
                // SAFETY: Synchronous translation failed before publication.
                unsafe { ops.lifetime.destroy(pipeline) };
            }
            ok
        },
    );
    if ok { pipeline } else { ptr::null_mut() }
}

/// # Safety
/// Release one creator or worker reference. For a creator, shared reports
/// whether the pipeline has a registry key. Hold none of the native locks.
// SAFETY: Sole production pipeline release entry in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pipeline_release(
    ops: &Ops,
    pipeline: Pipeline,
    creator: bool,
    shared: bool,
) {
    if creator {
        if shared {
            // SAFETY: Prevent a new match until the last creator unlinks.
            unsafe { (ops.lock_registry)() };
        }
        // SAFETY: The creator holds its own reference through registry unlock.
        let refs = unsafe { ops.update(pipeline, ReferenceEvent::Close) };
        if shared {
            if refs.destroyed {
                // SAFETY: This is the last creator under the registry lock.
                unsafe { (ops.unlink)(pipeline) };
            }
            // SAFETY: Final release never nests the registry and device locks.
            unsafe { (ops.unlock_registry)() };
        }
    }
    // SAFETY: Both workers and creators drop exactly one reference.
    unsafe { ops.release(pipeline) };
}

/// # Safety
/// Retain the pipeline and its complete immutable variant key through publication.
// SAFETY: Sole entry for draw-time specialization in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_queue_job(jobs: &Jobs, pipeline: Pipeline, key: *const c_void) {
    // SAFETY: The native request holds its pipeline reference and draw key.
    unsafe { jobs.enqueue(pipeline, key) };
}

/// # Safety
/// Retain the pipeline, context and key scratch. Lookup populates the key
/// only after translation. No unclaimed variant pointer survives unlock.
// SAFETY: Sole poll entry in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pipeline_ready(
    translation: Translation,
    context: *mut c_void,
    lookup: unsafe extern "C" fn(*mut c_void) -> Action,
    missing: unsafe extern "C" fn(*mut c_void) -> bool,
    jobs: &Jobs,
    pipeline: Pipeline,
    key: *const c_void,
) -> i32 {
    use schedule::PollStep::*;
    schedule::draw_ready(
        translation,
        // SAFETY: The native lookup runs at most once after publication.
        || unsafe { lookup(context) },
        |step| match step {
            QueueTranslation => {
                // SAFETY: No variant key is needed for a translation.
                unsafe { jobs.enqueue(pipeline, ptr::null()) };
                true
            }
            QueueVariant => {
                // SAFETY: Lookup initialized the key and a second lookup
                // still found the variant missing.
                unsafe { jobs.enqueue(pipeline, key) };
                true
            }
            // SAFETY: The second lookup uses only initialized key scratch.
            StillMissing => unsafe { missing(context) },
            NoWorkers => {
                // SAFETY: Recheck the count under the queue lock after
                // publication, even if a worker has already consumed the job.
                unsafe {
                    (jobs.lock)();
                    let none = *jobs.threads == 0;
                    (jobs.unlock)(false);
                    none
                }
            }
        },
    )
}

/// # Safety
/// The compile queue owns every linked job and each job holds a reference.
/// Lock and finish callbacks retain each detached job until explicit release.
// SAFETY: Sole cancellation entry in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cancel_background(ops: &Ops) -> u32 {
    let jobs = ops.jobs;
    // SAFETY: Detach the queue before inspecting any pipeline. A newly
    // published job belongs to a subsequent pass through the queue.
    let head = unsafe {
        (jobs.lock)();
        let head = (*jobs.queue).drain();
        (jobs.unlock)(false);
        head
    };
    schedule::cancel_background(
        NonNull::new(head),
        |job| {
            let mut translation = Translation::Done;
            // SAFETY: The detached job retains its pipeline through finish.
            let variant = unsafe { (jobs.lock_cancel)(job.as_ptr(), &mut translation) };
            (variant, translation)
        },
        |job, action| {
            let job = job.as_ptr();
            // SAFETY: Save both pointers before the callback can forget
            // the variant. Unlock before dropping the job's own reference.
            unsafe {
                let next = (*job).next;
                let pipeline = (*job).pipeline;
                (jobs.finish_cancel)(job, action);
                ops.release(pipeline);
                (jobs.free)(job);
                NonNull::new(next)
            }
        },
    )
}
