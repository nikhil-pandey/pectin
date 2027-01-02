//! Pipeline ownership across creation, sharing and background compilation.
//! The registry protects creator lookup. The pipeline lock protects counts.
//! Neither lock is held while publishing a job or draining GPU work.

use super::{
    Constants, Descriptor, OwnedKey, deferred_names, release_key, share_deferred, share_key,
    translation,
};
use crate::pass_ffi::pending::{self, Pending};
use crate::render::stage::VariantKey;
use crate::render::{
    ColorPlan, Samples,
    templates::{Create, Names},
};
use crate::schedule::{self, Action, ReferenceEvent, References, Translation, Variant};
use crate::schedule_ffi::{Job, Queue};
use core::ffi::{c_char, c_int, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::ptr::{self, NonNull};
use core::sync::atomic::{AtomicU32, Ordering};

type Pipeline = *mut c_void;
type Entry = *mut c_void;

// The registry lock protects next and key. For a published pipeline the
// other fields, including every variant link, require its own mutex.
#[repr(C)]
pub(super) struct PipelineFields {
    next: *mut Pipeline,
    key: *mut OwnedKey,
    pub(super) translation: *mut i32,
    variants: *mut Entry,
    count: *mut u32,
    pub(super) name: *const c_char,
    pub(super) error: *mut c_char,
}

#[repr(C)]
pub(super) struct VariantFields {
    next: *mut Entry,
    key: *const VariantKey,
    pub(super) state: *mut u32,
    pub(super) ok: *mut bool,
    pub(super) serial: *mut u32,
    pub(super) error: *mut c_char,
}

const _: () = {
    assert!(size_of::<PipelineFields>() == 56 && align_of::<PipelineFields>() == 8);
    assert!(offset_of!(PipelineFields, next) == 0 && offset_of!(PipelineFields, key) == 8);
    assert!(
        offset_of!(PipelineFields, translation) == 16 && offset_of!(PipelineFields, variants) == 24
    );
    assert!(offset_of!(PipelineFields, count) == 32 && offset_of!(PipelineFields, name) == 40);
    assert!(offset_of!(PipelineFields, error) == 48);
    assert!(size_of::<VariantFields>() == 48 && align_of::<VariantFields>() == 8);
    assert!(offset_of!(VariantFields, next) == 0 && offset_of!(VariantFields, key) == 8);
    assert!(offset_of!(VariantFields, state) == 16 && offset_of!(VariantFields, ok) == 24);
    assert!(offset_of!(VariantFields, serial) == 32 && offset_of!(VariantFields, error) == 40);
};

/// # Safety
/// Hold the owning lock over an acyclic list. Each live node lends
/// its writable successor slot. No links may change during traversal.
unsafe fn unlink(
    mut slot: *mut *mut c_void,
    target: *mut c_void,
    next: impl Fn(*mut c_void) -> *mut *mut c_void,
) {
    loop {
        // SAFETY: The lock keeps this head or successor slot live.
        let node = unsafe { *slot };
        if node.is_null() {
            return;
        }
        let successor = next(node);
        if node == target {
            // SAFETY: The two slots belong to distinct list positions.
            unsafe { *slot = *successor };
            return;
        }
        slot = successor;
    }
}

#[repr(C)]
struct Retired {
    next: *mut c_void,
    device: *mut c_void,
    pipeline: *mut c_void,
}

// The public setter publishes a scalar limit independently of the queue.
static THREAD_LIMIT: AtomicU32 = AtomicU32::new(0);

// SAFETY: Sole process-wide compiler limit setter from mfcs.h.
#[unsafe(no_mangle)]
extern "C" fn mfrp_set_compile_threads(limit: u32) {
    set_thread_limit(limit);
}

pub(crate) fn set_thread_limit(limit: u32) {
    THREAD_LIMIT.store(limit, Ordering::Relaxed);
}

#[repr(C)]
pub(super) struct Jobs {
    pub(super) queue: *mut Queue,
    threads: *mut u32,
    pub(super) lock: unsafe extern "C" fn() -> u32,
    pub(super) unlock: unsafe extern "C" fn(bool),
    active: unsafe extern "C" fn() -> i32,
    start: unsafe extern "C" fn() -> bool,
    allocate: unsafe extern "C" fn(Pipeline) -> *mut Job,
    allocate_variant: unsafe extern "C" fn(*const c_void, Variant) -> Entry,
    pub(super) pipeline: unsafe extern "C" fn(Pipeline) -> PipelineFields,
    pub(super) log: unsafe extern "C" fn(*const c_char, ...),
    pub(super) free: unsafe extern "C" fn(*mut Job),
    pub(super) variant: unsafe extern "C" fn(Entry) -> VariantFields,
    pub(super) notify: unsafe extern "C" fn(Pipeline),
    pub(super) lock_refs: unsafe extern "C" fn(Pipeline, *mut Translation) -> *mut References,
    pub(super) unlock_refs: unsafe extern "C" fn(Pipeline),
}

#[repr(C)]
pub(super) struct Ops {
    pub(super) jobs: &'static Jobs,
    pending: &'static pending::Ops,
    lock_registry: unsafe extern "C" fn() -> *mut Pipeline,
    unlock_registry: unsafe extern "C" fn(),
    lock_device: unsafe extern "C" fn(Pipeline) -> *mut c_void,
    retire: unsafe extern "C" fn(*mut c_void) -> Retired,
    drop_stages: unsafe extern "C" fn(Pipeline) -> OwnedKey,
    finish: unsafe extern "C" fn(Pipeline),
    free_variant: unsafe extern "C" fn(*mut c_void),
}

#[repr(C)]
#[derive(Default)]
struct Fresh {
    pipeline: Pipeline,
    refs: *mut References,
    names: *mut Names,
    tables: *mut [Constants; 2],
}

#[repr(C)]
struct Creation {
    lifetime: &'static Ops,
    allocate: unsafe extern "C" fn(*const Descriptor, &Samples, *const c_char) -> Fresh,
    colors: unsafe extern "C" fn(Pipeline, *const Descriptor, &ColorPlan),
    reserve: unsafe extern "C" fn(Pipeline) -> *mut Descriptor,
    count_translation: unsafe extern "C" fn(),
    refused: unsafe extern "C" fn(Pipeline, *const c_char),
    templates: &'static translation::Ops,
}

const _: () = {
    assert!(size_of::<Jobs>() == 120 && align_of::<Jobs>() == 8);
    assert!(offset_of!(Jobs, queue) == 0 && offset_of!(Jobs, threads) == 8);
    assert!(offset_of!(Jobs, lock) == 16 && offset_of!(Jobs, unlock) == 24);
    assert!(offset_of!(Jobs, active) == 32);
    assert!(offset_of!(Jobs, start) == 40 && offset_of!(Jobs, allocate) == 48);
    assert!(offset_of!(Jobs, allocate_variant) == 56 && offset_of!(Jobs, pipeline) == 64);
    assert!(offset_of!(Jobs, log) == 72 && offset_of!(Jobs, free) == 80);
    assert!(offset_of!(Jobs, variant) == 88 && offset_of!(Jobs, notify) == 96);
    assert!(offset_of!(Jobs, lock_refs) == 104 && offset_of!(Jobs, unlock_refs) == 112);
    assert!(size_of::<Retired>() == 24 && align_of::<Retired>() == 8);
    assert!(offset_of!(Retired, next) == 0 && offset_of!(Retired, device) == 8);
    assert!(offset_of!(Retired, pipeline) == 16);
    assert!(size_of::<Ops>() == 72 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, jobs) == 0 && offset_of!(Ops, pending) == 8);
    assert!(offset_of!(Ops, lock_registry) == 16 && offset_of!(Ops, unlock_registry) == 24);
    assert!(offset_of!(Ops, lock_device) == 32 && offset_of!(Ops, retire) == 40);
    assert!(offset_of!(Ops, drop_stages) == 48 && offset_of!(Ops, finish) == 56);
    assert!(offset_of!(Ops, free_variant) == 64);
    assert!(size_of::<Fresh>() == 32 && align_of::<Fresh>() == 8);
    assert!(offset_of!(Fresh, pipeline) == 0 && offset_of!(Fresh, refs) == 8);
    assert!(offset_of!(Fresh, names) == 16 && offset_of!(Fresh, tables) == 24);
    assert!(size_of::<Creation>() == 56 && align_of::<Creation>() == 8);
    assert!(offset_of!(Creation, lifetime) == 0 && offset_of!(Creation, allocate) == 8);
    assert!(offset_of!(Creation, colors) == 16 && offset_of!(Creation, reserve) == 24);
    assert!(offset_of!(Creation, count_translation) == 32 && offset_of!(Creation, refused) == 40);
    assert!(offset_of!(Creation, templates) == 48);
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
            // SAFETY: No readers or jobs remain. Only successful variants
            // own pipelines. V3D detaches borrowed programs before release.
            unsafe {
                let item = (self.retire)(variant);
                if !item.pipeline.is_null() {
                    pectin_graphics_v3d::compiler::release_render_pipeline(
                        item.device,
                        item.pipeline,
                    );
                }
                (self.free_variant)(variant);
                variant = item.next;
            }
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
    pub(super) unsafe fn release(&self, pipeline: Pipeline) {
        // SAFETY: Only the owner of the last reference may destroy the pipeline.
        if unsafe { self.update(pipeline, ReferenceEvent::Release) }.total == 0 {
            // SAFETY: The registry and all jobs have let go of the pipeline.
            unsafe { self.destroy(pipeline) };
        }
    }
}

impl Jobs {
    /// # Safety
    /// Hold the pipeline lock over a complete immutable key. The native
    /// allocation copies the key and captures the calling thread identity.
    pub(super) unsafe fn new_variant(
        &self,
        pipeline: Pipeline,
        key: *const c_void,
        initial: Variant,
    ) -> Entry {
        // SAFETY: The allocator returns a fresh zeroed node or null.
        let entry = unsafe { (self.allocate_variant)(key, initial) };
        if !entry.is_null() {
            // SAFETY: The fresh node remains disjoint from every published
            // link. Publish in newest-first order under the pipeline lock.
            unsafe {
                let owner = (self.pipeline)(pipeline);
                let fields = (self.variant)(entry);
                *fields.next = *owner.variants;
                *owner.variants = entry;
                *owner.count = (*owner.count).wrapping_add(1);
                *fields.serial = *owner.count;
            }
        }
        entry
    }

    /// # Safety
    /// Hold the pipeline lock over the list through the last yielded key
    /// borrow. An unclaimed queued node can disappear after unlock.
    pub(super) unsafe fn entries(
        &self,
        pipeline: Pipeline,
    ) -> impl Iterator<Item = (Entry, &VariantKey)> {
        // SAFETY: The caller pins the complete list and immutable keys.
        let mut cursor = unsafe { *(self.pipeline)(pipeline).variants };
        core::iter::from_fn(move || {
            let current = core::ptr::NonNull::new(cursor)?.as_ptr();
            // SAFETY: Each live node supplies an initialized next pointer
            // and its immutable key until the pipeline lock is released.
            unsafe {
                let fields = (self.variant)(current);
                cursor = *fields.next;
                Some((current, &*fields.key))
            }
        })
    }

    /// # Safety
    /// Supply a null pointer or a live entry under its pipeline lock.
    pub(super) unsafe fn status(&self, entry: Entry) -> (Variant, bool) {
        if entry.is_null() {
            return (Variant::Missing, false);
        }
        // SAFETY: The native enum is one 32-bit word. Read ok only once
        // state has reached Done under the same lock.
        unsafe {
            let fields = (self.variant)(entry);
            match *fields.state {
                0 => (Variant::Queued, false),
                1 => (Variant::Compiling, false),
                2 => (Variant::Done, *fields.ok),
                _ => unreachable!(),
            }
        }
    }

    /// # Safety
    /// Own the compiling entry outside the pipeline lock. Complete all
    /// joins, diagnostics and program writes before publishing the result.
    pub(super) unsafe fn publish_compile(&self, pipeline: Pipeline, entry: Entry, ok: bool) {
        // SAFETY: This entry is claimed, and its pipeline is retained until
        // the lock is released after waking all waiters.
        unsafe {
            (self.lock_refs)(pipeline, ptr::null_mut());
            let fields = (self.variant)(entry);
            *fields.ok = ok;
            *fields.state = Variant::Done as u32;
            (self.notify)(pipeline);
            (self.unlock_refs)(pipeline);
        }
    }

    /// # Safety
    /// Retain a live pipeline throughout. A non-null key is immutable and
    /// complete. The job allocator returns a new zero-linked node or null.
    pub(super) unsafe fn enqueue(&self, pipeline: Pipeline, key: *const c_void) {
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
                CreateVariant => unsafe {
                    (*job).variant = self.new_variant(pipeline, key, Variant::Queued);
                    return !(*job).variant.is_null();
                },
                // SAFETY: The pipeline is still locked and translation is pending.
                MarkTranslation => unsafe {
                    *(self.pipeline)(pipeline).translation = Translation::Queued as i32;
                },
                // SAFETY: The fresh job takes its own reference before unlock.
                Retain => unsafe { *refs = (*refs).update(ReferenceEvent::Queue) },
                // SAFETY: Each accepted or rejected request unlocks once.
                Unlock => unsafe { (self.unlock_refs)(pipeline) },
                Publish => {
                    // SAFETY: The retained job transfers to the queue. A worker
                    // can free it immediately upon unlocking the queue.
                    if unsafe { self.publish(job) } {
                        let action = if variant { c"compiled" } else { c"translated" };
                        // SAFETY: The caller retains the pipeline's terminated
                        // name independently of the job published above.
                        unsafe {
                            (self.log)(
                                c"mfrp: %s: no compile thread, %s at its first draw".as_ptr(),
                                (self.pipeline)(pipeline).name,
                                action.as_ptr(),
                            )
                        };
                    }
                }
                // SAFETY: A rejected node was never published or retained.
                Discard => unsafe { (self.free)(job) },
            }
            true
        });
    }
    pub(super) fn no_workers(&self) -> bool {
        // SAFETY: Recheck after publication under the queue lock. Native
        // code keeps both counters and the table live for the whole process.
        unsafe {
            (self.lock)();
            let none = *self.threads == 0;
            (self.unlock)(false);
            none
        }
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
                // Only a queue with no idle worker needs a fresh limit.
                let setting = super::integer_setting(c"MFRP_COMPILE_THREADS").unwrap_or(0);
                let configured = THREAD_LIMIT.load(Ordering::Relaxed);
                schedule::thread_limit(setting, configured, || {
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
    /// The error destination must be disjoint and writable for size bytes.
    unsafe fn deferred(
        &self,
        d: &Descriptor,
        fresh: &Fresh,
        error: *mut c_char,
        size: usize,
    ) -> Pipeline {
        let ops = self.lifetime;
        // SAFETY: Both stages are live and their names are terminated.
        let key = unsafe { share_key(d, false) };
        // SAFETY: The newly allocated pipeline exclusively owns both names.
        let valid = !key.bytes.is_null() && unsafe { deferred_names(d, &mut *fresh.names) };
        let out = if valid {
            // SAFETY: Only this unpublished pipeline can own the new descriptor.
            unsafe { (self.reserve)(fresh.pipeline) }
        } else {
            ptr::null_mut()
        };
        let mut existing = ptr::null_mut();
        if out.is_null() {
            // SAFETY: No registry entry has been published. The caller still
            // owns the error span, including when name or key preparation failed.
            unsafe { crate::pass_ffi::report(error.cast(), size, format_args!("out of memory")) };
        } else {
            // SAFETY: The registry lock pins every candidate and its key.
            // Only the fresh, disjoint descriptor and tables can be written.
            let registry = unsafe { (ops.lock_registry)() };
            // SAFETY: The registry protects keys and successor slots even
            // when another thread is translating one of the pipelines.
            existing = unsafe {
                share_deferred(
                    *registry,
                    &key,
                    |pipeline| {
                        let fields = (ops.jobs.pipeline)(pipeline);
                        (*fields.next, fields.key)
                    },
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
                    let fields = (ops.jobs.pipeline)(fresh.pipeline);
                    *fields.key = key;
                    *fields.translation = Translation::Pending as i32;
                    *fields.next = *registry;
                    *registry = fresh.pipeline;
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

// SAFETY: compiler_abi.c initializes this immutable table and the tables
// reachable from it before publishing the device. They live until exit.
unsafe extern "C" {
    static pectin_render_creation: Creation;
}

fn creation() -> &'static Creation {
    // SAFETY: The static table and its lifetime operations are immutable.
    unsafe { &pectin_render_creation }
}

/// # Safety
/// Enter without the pipeline lock and retain the creator's reference.
/// Translation writes the texture masks outside the lock until publication.
unsafe fn can_join(pipeline: Pipeline) -> bool {
    let jobs = creation().lifetime.jobs;
    let mut translation = Translation::Pending;
    // SAFETY: The live pipeline owns the mutex. The locked translation
    // state guards the fixed-position bit and the published texture masks.
    unsafe {
        (jobs.lock_refs)(pipeline, &raw mut translation);
        let result = if matches!(translation, Translation::Done) {
            let p = pipeline.cast::<super::PipelinePrefix>();
            let (vertex, fragment) = super::PipelinePrefix::read_only(p);
            crate::render::draw::can_join(
                (*p).fixed,
                vertex,
                fragment,
                (*p).vs.tex_mask,
                (*p).fs.tex_mask,
            )
        } else {
            false
        };
        (jobs.unlock_refs)(pipeline);
        result
    }
}

/// # Safety
/// Keep this pipeline alive and enter with its lock released.
// SAFETY: Sole implementation of the WindowServer admission query in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_can_join(pipeline: Pipeline) -> c_int {
    // SAFETY: The creator retains the pipeline throughout the query.
    unsafe { can_join(pipeline) }.into()
}

#[cfg(native_mip_cache)]
pub(crate) fn check_joining() {
    use crate::compiler_ffi::{calloc, free};

    // SAFETY: The adapter publishes sizeof and offsetof for the private
    // pipeline built against this SDK. pthread.h defines the two operations
    // on the mutex storage with null attributes selecting default behavior.
    unsafe extern "C" {
        static pectin_mip_pipeline_layout: [usize; 3];
        fn pthread_mutex_init(lock: *mut c_void, attributes: *const c_void) -> c_int;
        fn pthread_mutex_destroy(lock: *mut c_void) -> c_int;
    }

    // SAFETY: The fixture owns all fields exclusively between admission
    // queries. Only the real pipeline mutex is used. No worker is started.
    unsafe {
        let [size, lock, translation] = pectin_mip_pipeline_layout;
        let raw = calloc(1, size);
        assert!(!raw.is_null());
        let mutex = raw.byte_add(lock);
        pthread_mutex_init(mutex, ptr::null());
        let p = raw.cast::<super::PipelinePrefix>();
        let state = raw.byte_add(translation).cast::<c_int>();
        *(*p).vs.read_only.get_mut() = true;
        *(*p).fs.read_only.get_mut() = true;
        *state = 0; // RP_X_DONE
        assert!(!can_join(raw));
        (*p).fixed = true;
        assert!(can_join(raw));
        (*p).fs.tex_mask = 8;
        assert!(!can_join(raw));
        (*p).fs.tex_mask = 0;
        (*p).vs.tex_mask = 1;
        assert!(!can_join(raw));
        (*p).vs.tex_mask = 0;
        *(*p).fs.read_only.get_mut() = false;
        assert!(!can_join(raw));
        *(*p).fs.read_only.get_mut() = true;
        *state = 1; // RP_X_PENDING
        assert!(!can_join(raw));
        pthread_mutex_destroy(mutex);
        free(raw);
    }
}

/// # Safety
/// Retain all selected descriptors and lend an exclusive diagnostic buffer
/// with a writable first byte even at a zero formatting limit.
// SAFETY: Sole Metal creation entry in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_pipeline_create(
    descriptor: *const Descriptor,
    error: *mut c_char,
    size: usize,
) -> Pipeline {
    // SAFETY: Forward the same borrowed descriptor and diagnostic span.
    unsafe { create_render_pipeline(descriptor, error.cast(), size) }
}

/// # Safety
/// Finish backend initialization before entry. When ready, retain the
/// immutable descriptor, names, AIR and selected constants until return.
/// Lend a separate writable first diagnostic byte even at a zero limit.
pub(crate) unsafe fn create_render_pipeline(
    mut descriptor: *const Descriptor,
    error: *mut u8,
    size: usize,
) -> Pipeline {
    let ops = creation();
    // SAFETY: The caller has synchronized with backend initialization.
    let ready = unsafe { *crate::compiler_ffi::startup::state().ready };
    let error = error.cast::<c_char>();
    // SAFETY: The native entry always requires a writable first byte.
    unsafe { error.write(0) };
    if !ready {
        // SAFETY: No fields of the caller's descriptor have been read yet.
        unsafe {
            crate::pass_ffi::report(
                error.cast(),
                size,
                format_args!("GPU back end not initialised"),
            )
        };
        return ptr::null_mut();
    }
    // SAFETY: A ready backend requires a live descriptor throughout creation.
    let d = unsafe { &*descriptor };
    let mut fresh = Fresh::default();
    let mut vertex_only = MaybeUninit::<Descriptor>::uninit();
    let ok = d
        .stages()
        .create(&d.state, d.defer_translation != 0, |step| {
            match step {
                Create::VertexOnly => {
                    // SAFETY: Copy the full descriptor including inactive linked
                    // fields into disjoint scratch. Only the fragment module changes.
                    unsafe {
                        let copy = vertex_only.as_mut_ptr();
                        copy.copy_from_nonoverlapping(d, 1);
                        (*copy).fs_bitcode = ptr::null();
                        descriptor = copy;
                    }
                }
                Create::Reject(message) => {
                    // SAFETY: The error span is exclusive through every rejection.
                    unsafe { crate::pass_ffi::report(error.cast(), size, message) };
                    return false;
                }
                Create::Allocate(samples) => {
                    // SAFETY: Either descriptor remains live until creation returns.
                    // Pass raw, terminated stage names without converting to UTF-8.
                    let fragment = if unsafe { (*descriptor).fs_bitcode.is_null() } {
                        c"-".as_ptr()
                    } else {
                        d.fs_name
                    };
                    // SAFETY: The native allocator initializes the pipeline's
                    // mutex, condition variable and descriptor fields synchronously.
                    fresh = unsafe { (ops.allocate)(descriptor, samples, fragment) };
                    if fresh.pipeline.is_null() {
                        // SAFETY: No ownership transferred on failure.
                        unsafe {
                            crate::pass_ffi::report(
                                error.cast(),
                                size,
                                format_args!("out of memory"),
                            )
                        };
                        return false;
                    }
                    // SAFETY: Only the creator can access the fresh reference count.
                    unsafe { *fresh.refs = References::default().update(ReferenceEvent::Create) };
                }
                Create::Colors(colors) => {
                    // SAFETY: Allocation succeeded and the plan passed validation.
                    unsafe { (ops.colors)(fresh.pipeline, descriptor, colors) };
                }
                Create::Free => {
                    // SAFETY: A rejected descriptor owns only the native allocation.
                    unsafe { crate::compiler_ffi::free(fresh.pipeline) };
                }
                Create::Defer => {
                    // SAFETY: Only a rasterizing, unlinked pair can reach deferred
                    // creation. It consumes the original pipeline on all paths.
                    fresh.pipeline = unsafe { ops.deferred(d, &fresh, error, size) };
                    return !fresh.pipeline.is_null();
                }
                Create::Translate => {
                    let source = translation::Source {
                        pipeline: fresh.pipeline,
                        descriptor,
                        error,
                        size,
                    };
                    // SAFETY: Translation exclusively owns both unpublished stages.
                    // Count once, immediately before starting the synchronous work.
                    return unsafe {
                        (ops.count_translation)();
                        source.translate(ops.templates)
                    };
                }
                Create::Destroy => {
                    // SAFETY: The failed pipeline and terminated error remain live
                    // through logging. Teardown then consumes this unpublished owner.
                    unsafe {
                        (ops.refused)(fresh.pipeline, error);
                        ops.lifetime.destroy(fresh.pipeline);
                    }
                }
            }
            true
        });
    if ok { fresh.pipeline } else { ptr::null_mut() }
}

/// # Safety
/// Pass null or release a single creator reference outside all native locks.
// SAFETY: Sole Metal destruction entry in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_pipeline_destroy(pipeline: Pipeline) {
    // SAFETY: Transfer the caller's creator reference exactly once.
    unsafe { destroy_render_pipeline(pipeline) }
}

/// # Safety
/// Release one creator reference outside all native locks. A null handle
/// carries no reference.
pub(crate) unsafe fn destroy_render_pipeline(pipeline: Pipeline) {
    if pipeline.is_null() {
        return;
    }
    let ops = creation().lifetime;
    // SAFETY: Publication fixes the registry key for the lifetime of the
    // pipeline. This creator keeps the key alive through registry unlock.
    let shared = unsafe { !(*(ops.jobs.pipeline)(pipeline).key).bytes.is_null() };
    let registry = shared.then(|| {
        // SAFETY: Prevent a new match until the last creator unlinks.
        unsafe { (ops.lock_registry)() }
    });
    // SAFETY: The creator holds its own reference through registry unlock.
    let refs = unsafe { ops.update(pipeline, ReferenceEvent::Close) };
    if let Some(registry) = registry {
        if refs.destroyed {
            // SAFETY: The last creator unlinks under the registry lock.
            unsafe { unlink(registry, pipeline, |p| (ops.jobs.pipeline)(p).next) };
        }
        // SAFETY: Final release never nests the registry and device locks.
        unsafe { (ops.unlock_registry)() };
    }
    // SAFETY: The creator drops exactly one reference after unlinking.
    unsafe { ops.release(pipeline) };
}

// SAFETY: Sole Metal cancellation entry in mfcs.h. The queue lock
// serializes detachment and the queue retains each pending pipeline.
#[unsafe(no_mangle)]
extern "C" fn mfrp_cancel_background() -> u32 {
    cancel_queued()
}

#[cfg(native_mfcs_test)]
/// # Safety
/// Retain this live pipeline through the complete status query and hold
/// no pipeline locks on entry.
pub(crate) unsafe fn capture_status(pipeline: Pipeline) -> (i32, u32) {
    let mut translation = Translation::Pending;
    // SAFETY: The creator's reference keeps the native lock alive. Hold
    // it through the complete list traversal and all variant state reads.
    unsafe {
        let jobs = creation().lifetime.jobs;
        (jobs.lock_refs)(pipeline, &raw mut translation);
        let result = {
            let mut entries = jobs.entries(pipeline);
            schedule::pipeline_status(translation, || {
                entries
                    .next()
                    .map_or(Variant::Missing, |(entry, _)| jobs.status(entry).0)
            })
        };
        (jobs.unlock_refs)(pipeline);
        result
    }
}

pub(crate) fn cancel_queued() -> u32 {
    let ops = creation().lifetime;
    // SAFETY: The shared queue holds every job and pipeline reference.
    let dropped = unsafe { cancel_background(ops) };
    if dropped != 0 {
        // SAFETY: The native logger takes one unsigned count for %u.
        unsafe {
            (ops.jobs.log)(
                c"mfrp: %u background translations / compiles cancelled".as_ptr(),
                dropped,
            )
        };
    }
    dropped
}

/// # Safety
/// Use the queue's matching lifetime operations. The linked jobs must
/// own references until each cancellation has been processed.
unsafe fn cancel_background(ops: &Ops) -> u32 {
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
            unsafe {
                let node = job.as_ptr();
                (jobs.lock_refs)((*node).pipeline, &mut translation);
                (jobs.status((*node).variant).0, translation)
            }
        },
        |job, action| {
            let job = job.as_ptr();
            // SAFETY: Save both pointers before the callback can forget
            // the variant. Unlock before dropping the job's own reference.
            unsafe {
                let next = (*job).next;
                let pipeline = (*job).pipeline;
                match action {
                    Action::Reset => {
                        *(jobs.pipeline)(pipeline).translation = Translation::Pending as i32;
                    }
                    Action::Forget => {
                        let entry = (*job).variant;
                        unlink((jobs.pipeline)(pipeline).variants, entry, |v| {
                            (jobs.variant)(v).next
                        });
                        (ops.free_variant)(entry);
                    }
                    _ => {}
                }
                (jobs.unlock_refs)(pipeline);
                ops.release(pipeline);
                (jobs.free)(job);
                NonNull::new(next)
            }
        },
    )
}
