//! Private compile queue ABI from mfcs_render.h.
#![allow(
    unsafe_code,
    reason = "Call synchronous native compiler steps and borrow the locked job queue"
)]

use crate::schedule::{self, Action, Request, Translation, Variant, compile};
use core::ffi::c_void;
use core::mem::offset_of;
use core::ptr::null_mut;

// SAFETY: Unique by-value export. Native discriminants are checked in mfcs_render.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_translation_action(
    state: Translation,
    request: Request,
    destroyed: bool,
) -> Action {
    state.action(request, destroyed)
}

// SAFETY: Unique by-value export matching mfcs_render.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_variant_action(
    state: Variant,
    request: Request,
    ok: bool,
    destroyed: bool,
) -> Action {
    state.action(request, ok, destroyed)
}

/// # Safety
/// Hold the pipeline lock and keep its reference and context live. The
/// callback must wait or run synchronously without unwinding, returning a
/// valid translation state with the lock held again in either case.
// SAFETY: Sole definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ensure_translated(
    state: Translation,
    context: *mut c_void,
    advance: unsafe extern "C" fn(*mut c_void, Action) -> Translation,
) -> bool {
    // SAFETY: Only Wait and Run are requested. Rust never borrows the pipeline.
    schedule::ensure_translated(state, |action| unsafe { advance(context, action) })
}

/// # Safety
/// Own the running translation. Keep the pipeline, its deferred description
/// and the private error and prediction storage live through the last step.
/// The callback must complete each step synchronously without unwinding.
// SAFETY: Sole definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_run_translation(
    configured: bool,
    context: *mut c_void,
    perform: unsafe extern "C" fn(*mut c_void, schedule::TranslationStep) -> bool,
) {
    // SAFETY: The context remains native and is never retained across calls.
    schedule::run_translation(configured, |step| unsafe { perform(context, step) });
}

/// # Safety
/// Hold the pipeline lock and supply a matching Draw, Predict or Worker
/// request. Retain the pipeline and context until return, including the draw
/// key and diagnostics when applicable. A worker must hold its queued job's
/// reference. Steps run synchronously without unwinding. Rust requests one
/// final unlock on every path and never borrows the variant across a wait.
// SAFETY: Sole definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_schedule_variant(
    state: Variant,
    request: Request,
    destroyed: bool,
    context: *mut c_void,
    perform: unsafe extern "C" fn(*mut c_void, schedule::VariantStep) -> bool,
) -> bool {
    // SAFETY: The native callback owns all state, including runner and lock.
    schedule::schedule_variant(state, request, destroyed, |step| unsafe {
        perform(context, step)
    })
}

/// # Safety
/// Retain the pipeline, draw state, output and temporary key until return.
/// Both callbacks must run synchronously without unwinding. Lookup must
/// return a valid Action and must not retain an unclaimed variant pointer.
// SAFETY: Sole definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_draw_ready(
    translation: Translation,
    context: *mut c_void,
    lookup: unsafe extern "C" fn(*mut c_void) -> Action,
    perform: unsafe extern "C" fn(*mut c_void, schedule::PollStep) -> bool,
) -> i32 {
    schedule::draw_ready(
        translation,
        // SAFETY: Lookup runs at most once after publication, before any key use.
        || unsafe { lookup(context) },
        // SAFETY: Calls are sequential. Rust never dereferences the shared context.
        |step| unsafe { perform(context, step) },
    )
}

/// # Safety
/// Hold the pipeline lock and retain the pipeline and any variant key until
/// return. Supply a fresh unlinked job. The synchronous non-unwinding steps
/// must unlock exactly when requested and consume the job on the final step.
// SAFETY: Sole definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_queue_job(
    variant: bool,
    translation: Translation,
    destroyed: bool,
    context: *mut c_void,
    perform: unsafe extern "C" fn(*mut c_void, schedule::QueueStep) -> bool,
) {
    // SAFETY: Rust never borrows the job or touches it after publication.
    schedule::queue_job(variant, translation, destroyed, |step| unsafe {
        perform(context, step)
    });
}

/// # Safety
/// Exclusively lend the initialized worker count under the queue lock.
/// Neither callback may unwind, access the count or release the lock.
// SAFETY: Sole definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_assign_worker(
    threads: &mut u32,
    idle: u32,
    limit: unsafe extern "C" fn() -> u32,
    start: unsafe extern "C" fn() -> bool,
) -> bool {
    schedule::assign_worker(
        threads,
        idle,
        // SAFETY: The query reads only the configured limit and CPU settings.
        || unsafe { limit() },
        // SAFETY: A started worker acquires the queue lock before taking work.
        || unsafe { start() },
    )
}

/// # Safety
/// Supply a non-unwinding callback returning the active CPU count or zero on failure.
// SAFETY: Unique definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_compile_threads(
    setting: i32,
    configured: u32,
    active: unsafe extern "C" fn() -> i32,
) -> u32 {
    // SAFETY: The native query has no arguments and borrows no queue state.
    schedule::thread_limit(setting, configured, || unsafe { active() })
}

// C allocates the job and retains its pipeline until the worker or cancelling
// thread has processed it. Rust never dereferences the payload pointers.
#[repr(C)]
struct Job {
    next: *mut Job,
    pipeline: *mut c_void,
    variant: *mut c_void,
}

#[repr(C)]
#[derive(Default)]
struct Queue {
    head: *mut Job,
    tail: *mut Job,
}

const _: () = {
    assert!(size_of::<Job>() == 24 && align_of::<Job>() == 8);
    assert!(
        offset_of!(Job, next) == 0
            && offset_of!(Job, pipeline) == 8
            && offset_of!(Job, variant) == 16
    );
    assert!(size_of::<Queue>() == 16 && align_of::<Queue>() == 8);
    assert!(offset_of!(Queue, head) == 0 && offset_of!(Queue, tail) == 8);
};

/// # Safety
/// Hold the queue lock and lend a finite list of live jobs until return.
// SAFETY: Unique definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_compile_pending(queue: &Queue) -> u32 {
    let mut cursor = queue.head;
    let mut count = 0u32;
    while !cursor.is_null() {
        // SAFETY: All links are initialized and stable under the queue lock.
        cursor = unsafe { (*cursor).next };
        count = count.wrapping_add(1);
    }
    count
}

/// # Safety
/// Keep the pipeline locked. The synchronous callback advances the supplied
/// cursor, returning a valid state or Missing at the end. It must not retain
/// the cursor or unwind. Supply a disjoint writable status or null.
// SAFETY: Unique definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pipeline_status(
    state: Translation,
    mut cursor: *const c_void,
    next: unsafe extern "C" fn(*mut *const c_void) -> Variant,
    translated: *mut i32,
) -> u32 {
    let (status, completed) = schedule::pipeline_status(state, || {
        // SAFETY: The lock keeps all variants live for this traversal.
        unsafe { next(&mut cursor) }
    });
    if !translated.is_null() {
        // SAFETY: A non-null pointer designates one writable native int.
        unsafe { translated.write(status) };
    }
    completed
}

/// # Safety
/// Exclusively own the initialized queue and all its live, disjoint nodes under
/// the queue lock. The new job must be initialized, unlinked, disjoint from the
/// list and kept alive and untouched until returned by pop or drain.
// SAFETY: Sole definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_compile_push(queue: &mut Queue, job: *mut Job) {
    if queue.tail.is_null() {
        queue.head = job;
    } else {
        // SAFETY: The live tail is exclusively held and the new node is disjoint.
        unsafe { (*queue.tail).next = job };
    }
    queue.tail = job;
}

/// # Safety
/// Hold the queue lock and exclusively own the initialized queue and all
/// linked jobs. Only the removed job transfers to the caller.
// SAFETY: Sole definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_compile_pop(queue: &mut Queue) -> *mut Job {
    let job = queue.head;
    if !job.is_null() {
        // SAFETY: The live head has an initialized next field under the lock.
        queue.head = unsafe { (*job).next };
        if queue.head.is_null() {
            queue.tail = null_mut();
        }
    }
    job
}

/// # Safety
/// Exclusively own the queue under its lock. The caller takes ownership of
/// the complete detached list and must release every job and pipeline reference.
// SAFETY: Sole definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_compile_drain(queue: &mut Queue) -> *mut Job {
    core::mem::take(queue).head
}

/// # Safety
/// Transfer a detached list of live jobs, each holding a pipeline reference.
/// Lock must acquire the pipeline lock and supply valid states. Finish must
/// apply the action, unlock, release the reference and job, and return the
/// next detached job or null. Neither callback may unwind or retain outputs.
// SAFETY: Sole definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cancel_background(
    head: *mut Job,
    lock: unsafe extern "C" fn(*mut Job, *mut Translation) -> Variant,
    finish: unsafe extern "C" fn(*mut Job, Action) -> *mut Job,
) -> u32 {
    use core::ptr::NonNull;
    schedule::cancel_background(
        NonNull::new(head),
        |job| {
            let mut translation = Translation::Done;
            // SAFETY: This job remains live and the output is local to this call.
            let variant = unsafe { lock(job.as_ptr(), &mut translation) };
            (variant, translation)
        },
        |job, action| {
            // SAFETY: The lock is held. No job is used after its final step.
            NonNull::new(unsafe { finish(job.as_ptr(), action) })
        },
    )
}

/// # Safety
/// Join both workers first and keep the variant, pipeline and job records
/// live through the call. Each synchronous operation must consume only the
/// indicated resources, without unwinding or retaining the stack context.
// SAFETY: Unique export matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_finish_vertex(
    started: bool,
    vertex: bool,
    fragment: bool,
    coordinate: bool,
    context: *mut c_void,
    perform: unsafe extern "C" fn(*mut c_void, schedule::VertexStep) -> bool,
) -> schedule::VertexResult {
    // SAFETY: The joined native jobs are accessed only through this callback.
    schedule::finish_vertex(started, vertex, fragment, coordinate, |step| unsafe {
        perform(context, step)
    })
}

// SAFETY: Unique by-value export matching the events and record in mfcs_render.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_pipeline_refs(
    refs: schedule::References,
    event: schedule::ReferenceEvent,
) -> schedule::References {
    refs.update(event)
}

/// # Safety
/// The pipeline lock must pin all list links and initialized, immutable
/// bindings for this call. Each next operation must advance the native
/// cursor and return its key or null at the end. Probes read only the
/// current published variant. Neither callback may unwind or retain Rust
/// storage.
// SAFETY: Sole definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_vs_lender(
    bindings: &compile::Bindings,
    layer: u8,
    points: u8,
    compiled_fragment: bool,
    context: *mut c_void,
    next: unsafe extern "C" fn(*mut c_void, *mut compile::Candidate) -> *const compile::Bindings,
    probe: unsafe extern "C" fn(*mut c_void, compile::Probe) -> bool,
) -> bool {
    let candidates = core::iter::from_fn(|| {
        let mut candidate = compile::Candidate::default();
        // SAFETY: The cursor only yields immutable, initialized keys pinned
        // by the lock. It writes metadata to this call's exclusive output.
        let key = unsafe { next(context, &mut candidate).as_ref() }?;
        Some((candidate, key))
    });
    compile::lender(
        bindings,
        layer,
        points,
        compiled_fragment,
        candidates,
        |step| {
            // SAFETY: The cursor still identifies the same completed variant.
            unsafe { probe(context, step) }
        },
    )
}

/// # Safety
/// Supply a live prediction and prepared shader for each synchronous step.
/// A successful start transfers the clone to a worker whose job storage must
/// remain live until the caller joins it. The callback must not unwind.
// SAFETY: Sole definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_start_vertex(
    enabled: bool,
    valid: bool,
    context: *mut c_void,
    perform: unsafe extern "C" fn(*mut c_void, compile::Prediction) -> bool,
) -> bool {
    // SAFETY: The native prediction is never borrowed or retained by Rust.
    compile::start_vertex(enabled, valid, |step| unsafe { perform(context, step) })
}

/// # Safety
/// Hold a live pipeline reference and exclusively own the compiling variant.
/// Supply a live native job through all steps. Callbacks must complete each
/// operation without unwinding, join any started workers when requested and
/// consume each shader only on its designated transfer or release step.
// SAFETY: Sole definition matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_compile_variant(
    options: compile::Options,
    context: *mut c_void,
    perform: unsafe extern "C" fn(*mut c_void, compile::Step, u8) -> bool,
    vertex: unsafe extern "C" fn(*mut c_void, schedule::VertexStep) -> bool,
) -> compile::Outcome {
    compile::run(
        options,
        // SAFETY: The job stays native, including storage shared with workers.
        |step, primitive| unsafe { perform(context, step, primitive) },
        // SAFETY: Both worker jobs have completed before any finishing step.
        |step| unsafe { vertex(context, step) },
    )
}
