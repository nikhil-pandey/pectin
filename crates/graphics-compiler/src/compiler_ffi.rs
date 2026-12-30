//! Synchronous Metal callbacks and value records from graphics/compiler/mfcs_dispatch.h.
#![allow(
    unsafe_code,
    reason = "C exports and the caller-owned compute submission callback"
)]

mod bindings;
mod cache;
#[cfg(feature = "comparison")]
mod comparison;

use crate::compiler::{self, Plan, RunResult, Slice, WorkgroupBox};
use crate::pass_ffi::pending::{self, Pending};
use crate::shadow_ffi::storage::Hold;
use core::cell::Cell;
use core::ffi::{CStr, c_char, c_int, c_void};

// SAFETY: stdlib.h and stdio.h. All variadic arguments follow C promotion.
unsafe extern "C" {
    fn getenv(name: *const c_char) -> *const c_char;
    fn snprintf(out: *mut c_char, capacity: usize, format: *const c_char, ...) -> c_int;
}

#[repr(C)]
struct Size {
    axis: [u32; 3],
}

const _: () = {
    assert!(size_of::<Size>() == 12 && align_of::<Size>() == 4);
    assert!(core::mem::offset_of!(Size, axis) == 0);
};

type Submit = unsafe extern "C" fn(*mut c_void, Slice, *mut u64) -> bool;

#[repr(C)]
struct Launch {
    region: WorkgroupBox,
    physical: Size,
    us_per_wg: f32,
    peak_us: f32,
    uneven: bool,
    context: *mut c_void,
    submit: Option<Submit>,
    device: *mut c_void,
    last_us: Option<extern "C" fn() -> u64>,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Launch>() == 104 && align_of::<Launch>() == 8);
    assert!(offset_of!(Launch, region) == 0 && offset_of!(Launch, physical) == 44);
    assert!(offset_of!(Launch, us_per_wg) == 56 && offset_of!(Launch, peak_us) == 60);
    assert!(offset_of!(Launch, uneven) == 64 && offset_of!(Launch, context) == 72);
    assert!(offset_of!(Launch, submit) == 80 && offset_of!(Launch, device) == 88);
    assert!(offset_of!(Launch, last_us) == 96);
};

fn run_box(
    launch: Launch,
    submit: impl Fn(&Launch, Slice) -> Option<u64>,
    decay: impl FnOnce(f32, f32) -> f32,
) -> RunResult {
    compiler::run(
        launch.region,
        launch.physical.axis,
        launch.uneven,
        launch.us_per_wg,
        launch.peak_us,
        |slice| submit(&launch, slice),
        decay,
    )
}

/// # Safety
/// Retain the device, compiled pipeline, bindings and exclusive dispatch
/// descriptor through synchronous submission. The comparison submit hook
/// may replace these with its own context. Callbacks cannot unwind, retain
/// temporaries or reenter the compiler.
unsafe fn submit_slice(launch: &Launch, slice: Slice) -> Option<u64> {
    #[cfg(feature = "comparison")]
    if launch.submit.is_some() {
        // SAFETY: The partial-group fixture keeps its interpreter and
        // descriptor live through the synchronous submission.
        return unsafe { comparison::submit_slice(launch, slice) };
    }
    let elapsed = launch.last_us?;
    // SAFETY: The compiler lock protects the complete descriptor
    // and per-device scratch slots through the final slice.
    let ok = unsafe {
        pectin_graphics_v3d::compiler::run_slice(
            launch.device,
            launch.context,
            slice.base,
            slice.groups,
            slice.not_first != 0,
            slice.not_last != 0,
        )
    };
    ok.then(|| elapsed())
}

/// # Safety
/// Hold the compiler lock and supply a live dispatch context, a compiled
/// variant for each box, and exactly the acquired prefix of the shadow array.
/// Both callbacks must run synchronously without unwinding. The box callback
/// retains all resources. The step callback releases only the indicated
/// shadow or buffer arrays and must leave the other context fields live.
// SAFETY: Unique implementation of pectin_cs_finish in mfcs_dispatch.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_finish(
    ready: bool,
    boxes: u32,
    shadows: u32,
    writes: u32,
    used: u32,
    logging: bool,
    context: *mut c_void,
    run_box: unsafe extern "C" fn(*mut c_void, u32) -> RunResult,
    apply: unsafe extern "C" fn(*mut c_void, compiler::SubmitStep, u32, RunResult),
) -> bool {
    compiler::Submission {
        ready,
        boxes,
        shadows,
        writes,
        log_textures: logging.then_some(used),
    }
    .finish(
        // SAFETY: Only compiled indices are selected, before releasing any bindings.
        |index| unsafe { run_box(context, index) },
        // SAFETY: Each acquired shadow is released once, then both allocations.
        // Later callbacks use only live textures and diagnostic fields.
        |step, index, total| unsafe { apply(context, step, index, total) },
    )
}

use crate::compiler::Usage;

// SAFETY: Unique value-only export matching mfcs_dispatch.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_cs_thread_limit(usage: Usage, advertised: bool) -> u32 {
    usage.thread_limit(advertised)
}

use crate::pass::Texture;
use crate::texture::{INLINE, SLOTS, Sampler};
use crate::texture_ffi::{bound_sampler, bound_texture, inline_samplers};
use core::mem::MaybeUninit;

use crate::compiler::variant;

// SAFETY: Unique value-only implementation matching mfcs_dispatch.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_cs_imageblock_size(components: u32, bits: u32, offset: u64) -> bool {
    variant::imageblock_size(components, bits, offset)
}

// SAFETY: Unique value-only implementation matching mfcs_dispatch.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_cs_workgroup_size(
    render: bool,
    width: u32,
    components: u32,
    bits: u32,
) -> bool {
    variant::workgroup_size(render, width, components, bits)
}

// SAFETY: Unique value-only implementation matching mfcs_dispatch.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_cs_offset_slot(base: u32, offset: u64, components: u32) -> i32 {
    variant::offset_slot(base, offset, components)
}

// SAFETY: Unique value-only implementation matching mfcs_dispatch.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_cs_packed_words(
    components: u32,
    bits: u32,
    full_mask: bool,
    base: u32,
    alignment: u32,
    offset: u32,
) -> u32 {
    variant::packed_words(components, bits, full_mask, base, alignment, offset)
}

use crate::compiler::dispatch::{Dispatch, Driver, Outcome, bind_units};
use crate::shadow::JobView;
use crate::texture::tmu::Binding;
use crate::tmu_ffi::ComputeResources;

use crate::compiler::prepare::{self, VariantKey};
use crate::pass::Diagnostic;

// Mesa projects only the AIR declarations and template shared size.
// Binding fields remain untouched until the workgroup plan is valid.
#[repr(C)]
#[derive(Clone, Copy)]
struct Inputs {
    block: compiler::ImageBlock,
    shared: u32,
    mask: u32,
    required: *const u32,
    inline_count: *const u32,
    dimensions: *const [MaybeUninit<u8>; SLOTS],
    bits: *const [MaybeUninit<u64>; INLINE],
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Inputs>() == 72 && align_of::<Inputs>() == 8);
    assert!(offset_of!(Inputs, block) == 0 && offset_of!(Inputs, shared) == 28);
    assert!(offset_of!(Inputs, mask) == 32 && offset_of!(Inputs, required) == 40);
    assert!(offset_of!(Inputs, inline_count) == 48 && offset_of!(Inputs, dimensions) == 56);
    assert!(offset_of!(Inputs, bits) == 64);
};

/// # Safety
/// A null usage means unavailable. Otherwise supply readable group counts
/// through the first zero. For nonempty work supply an initialized usage,
/// three local dimensions and either null or three grid dimensions. Keep
/// them and all projected inputs aligned, live and immutable through binding.
/// A valid plan requires a live binding table. Pending work also supplies
/// the handle, VA and ownership flag of each slot inspected during waits.
/// For each active slot, lend initialized memory sizes, binding flags and
/// bound descriptors with their AIR dimensions. Initialize the declared
/// inline sampler prefix. Keep the native context live, the zeroed diagnostic
/// exclusive and all callbacks synchronous and non-unwinding. Lock grants
/// the exclusive resources required by the dispatch. Until unlock the context may
/// read the plan. Each lookup borrows the current box key only until
/// resolution and supplies the private cursor and output required by
/// cache::Request::resolve. Unlock must drop the plan, release the compiler
/// lock and report any native diagnostic.
/// After preparation, resources lends the first variant's complete unit
/// prefix, descriptor tables, initialized keys, 64 KiB mapped scratch, 47
/// exclusive wrappers, a writable dispatch and a disjoint error buffer.
/// Each declared buffer initializes the fields required by Bindings::buffer.
/// Nonempty uploads remain readable and disjoint from scratch. Address-reading
/// pipelines supply the list required by bind_used. The shadow job lends one exclusive
/// slot per acquired texture until release. Bind_unit consumes the borrowed
/// sampler binding immediately or reports a format error on null.
/// A ready pipeline retains a NUL-terminated name through submission.
// SAFETY: Sole implementation of pectin_cs_dispatch in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_dispatch(
    usage: *const Usage,
    source: *const bindings::Bindings,
    name: *const c_char,
    groups: *const u32,
    local: *const [u32; 3],
    grid: *const [u32; 3],
    context: *mut c_void,
    inputs: unsafe extern "C" fn(*mut c_void) -> Inputs,
    half_to_float: extern "C" fn(u16) -> f32,
    lock: unsafe extern "C" fn(*mut c_void, *const Plan) -> Locked,
    unlock: unsafe extern "C" fn(*mut c_void) -> bool,
    ops: &LaunchOps,
    begin: unsafe extern "C" fn(*mut c_void, u32, &VariantKey) -> cache::Request,
    variants: &cache::Ops,
    queue: &pending::Ops,
    shadow: unsafe extern "C" fn(*mut c_void, u32) -> Hold,
    resources: unsafe extern "C" fn(*mut c_void) -> ComputeResources,
    request: *mut c_void,
    shadow_ops: &crate::shadow_ffi::acquisition::Ops,
    bind_unit: unsafe extern "C" fn(*mut c_void, u32, u32, Option<&Binding>),
    diagnostic: &mut Diagnostic,
) -> bool {
    let copies = crate::shadow_ffi::acquisition::Job {
        context: request,
        ops: shadow_ops,
    };
    prepare::dispatch(
        !usage.is_null(),
        // SAFETY: Read at most three counts, stopping at the first zero.
        |axis| unsafe { *groups.add(axis) },
        // SAFETY: Only a ready, nonempty request reaches these fields.
        || unsafe { (&*usage, *local, grid.as_ref().copied()) },
        |dispatch, key| {
            // SAFETY: A valid workgroup plan allows the native projection.
            let input = unsafe { inputs(context) };
            // SAFETY: The validated request supplies its tables. Inactive
            // fields remain MaybeUninit throughout the dispatch.
            let bindings = unsafe { &*source };
            // SAFETY: Only declared imageblock and dynamic lengths are read.
            let memory = unsafe { bindings.memory(input, *dispatch.local) };
            key.bind(
                memory,
                |stage| {
                    // SAFETY: Only after memory validation may we read the
                    // inline prefix.
                    let inline = unsafe {
                        inline_samplers(&*input.bits, *input.inline_count, half_to_float)
                    };
                    stage.compute(
                        dispatch,
                        // SAFETY: Only selected slots are read. Bound slots
                        // include their AIR dimension and initialized texture.
                        |slot| unsafe {
                            bound_texture(&bindings.textures[slot], &(*input.dimensions)[slot])
                        },
                        // SAFETY: Selected samplers have an initialized flag
                        // and valid ones provide the complete descriptor.
                        |slot| unsafe { bound_sampler(&bindings.samplers[slot]) },
                        inline,
                    )
                },
                // SAFETY: Only the validated bound slot whose format or
                // layout failed is inspected. Missing bindings need no fields.
                |slot| unsafe { bindings.textures[slot].assume_init_ref() },
            )
        },
        |plan, key| {
            // SAFETY: The native job borrows the immutable plan until unlock.
            let locked = unsafe { lock(context, plan) };
            // SAFETY: The binding tables remain live until the lock is released.
            let bindings = unsafe { &*source };
            let allocations = Cell::new(bindings::Used::default());
            let upload = |used| {
                // SAFETY: Every box has compiled, so the first variant and
                // exclusive scratch are available under the lock.
                let mut inputs = unsafe { resources(context) };
                // SAFETY: Only the validated texture slots contribute parameters.
                unsafe { inputs.upload(used) };
                (inputs.count, inputs)
            };
            let textures = |inputs: &ComputeResources, count, used, shadows: &mut u32| {
                bind_units(
                    count,
                    shadows,
                    |unit| {
                        // SAFETY: The compiled prefix, sampler keys and selected
                        // textures stay live through the entire locked dispatch.
                        let selected = unsafe { inputs.binding(unit, used) };
                        let Some((texture, binding, format)) =
                            selected.and_then(|(t, b)| b.format().map(|format| (t, b, format)))
                        else {
                            // SAFETY: Failure reports only the current compiled unit.
                            unsafe { bind_unit(context, unit, 0, None) };
                            return None;
                        };
                        let view = JobView::new(texture, format);
                        Some((view, binding.needs_mips, (texture, binding, format)))
                    },
                    |unit, slot, acquire, levels, (texture, binding, format)| {
                        if acquire {
                            let mut effective = *texture;
                            effective.levels = levels;
                            // SAFETY: A new slot belongs exclusively to this unit.
                            // The immediate copy completes before publication.
                            if unsafe { copies.compute(&effective, format, slot) }.is_null() {
                                return false;
                            }
                        }
                        // SAFETY: This slot owns a completed copy, new or shared.
                        unsafe { bind_unit(context, unit, slot, Some(&binding)) };
                        true
                    },
                )
            };
            // SAFETY: The compiler lock covers the pending queue until unlock.
            let pending = unsafe { Pending::locked(queue) };
            let mut prepare = |step, index, read| {
                use compiler::Preparation::*;
                match step {
                    Drain => pending.drain(),
                    Buffer | Texture => {
                        // SAFETY: The pending walk supplies the three access
                        // fields for every inspected buffer and texture.
                        pending.wait(unsafe { bindings.access(step, index, read) });
                    }
                    Compile => {
                        key.select(plan, index);
                        // SAFETY: Resolve one planned box under the compiler lock.
                        // The cursor drops its key borrow before the next box.
                        let request = unsafe { begin(context, index, key) };
                        // SAFETY: No other callback uses this cursor or output.
                        return unsafe { request.resolve(key, variants) };
                    }
                }
                true
            };
            let start = Cell::new(0);
            let finish = |step, index, result| {
                use compiler::SubmitStep::*;
                match step {
                    Begin => start.set(now_ns()),
                    Record => {
                        // SAFETY: The locked submission formats any failure
                        // before the timer stops and retains its pipeline name.
                        unsafe { (ops.finish)(context, step, index, result) };
                        let ns = now_ns().wrapping_sub(start.get());
                        // SAFETY: Only a ready, bound dispatch can reach Record.
                        let name = unsafe { CStr::from_ptr(name) };
                        record_compute(ns, Some(name));
                    }
                    // SAFETY: Each acquired slot transfers its pin or buffer once.
                    ReleaseShadow => unsafe {
                        pending.cache().release(shadow(context, index), true)
                    },
                    // SAFETY: Each array transfers once after final submission,
                    // including when either allocation failed.
                    FreeBuffers => unsafe { allocations.take().release() },
                    Invalidate => {
                        // SAFETY: Successful dispatch retains the writable textures.
                        if let Some((handle, sid)) = unsafe { bindings.written(index) } {
                            pending.cache().invalidate(handle, sid);
                        }
                    }
                    // SAFETY: Device timing, scratch arrays and diagnostics
                    // remain available through their final native use.
                    _ => unsafe { (ops.finish)(context, step, index, result) },
                }
            };
            let driver = Driver {
                prepare: &mut prepare,
                params: &upload,
                // SAFETY: Only declared slots supply buffer input fields.
                buffer: &|_, i| unsafe { bindings.buffer(i) },
                // SAFETY: Scratch reserves every copy and clear, and the
                // compiler lock keeps the dispatch and wrappers exclusive.
                bind_buffer: &|job, i, binding| unsafe {
                    bindings.bind_buffer(job, name, i, binding)
                },
                // SAFETY: Each active, validated storage slot has a dedicated wrapper.
                bind_storage: &|job, i| unsafe { bindings.bind_storage(job, i) },
                // SAFETY: Only address-reading pipelines reach this call.
                bind_used: &|job| unsafe { bindings.bind_used(job, &allocations) },
                bind_units: &textures,
                publish: &|job, mask, units| {
                    // SAFETY: The native descriptor stays exclusive through
                    // publication, including partial masks on binding failure.
                    unsafe { (*job.dispatch).publish(mask, units, plan.groups) };
                    job.logging
                },
                run_box: &|index| {
                    // SAFETY: The selected variant retains its launch and all
                    // bindings until timing is recorded, including on failure.
                    unsafe {
                        let launch = (ops.select_box)(context, index);
                        let result = run_box(
                            launch,
                            |job, slice| submit_slice(job, slice),
                            compiler::decay,
                        );
                        (ops.record_box)(context, index, result);
                        result
                    }
                },
                finish: &finish,
            };
            let result = locked.run(plan.count, driver);
            // SAFETY: Every outcome releases the same lock exactly once.
            let diagnosed = unsafe { unlock(context) };
            if matches!(result, Outcome::NoVariant) && diagnosed {
                Outcome::Failed
            } else {
                result
            }
        },
        diagnostic,
    )
}

#[repr(C)]
struct Locked {
    usage: Usage,
    buffers: u32,
    reads_addresses: bool,
    pending: bool,
    queued: bool,
}

#[repr(C)]
struct LaunchOps {
    select_box: unsafe extern "C" fn(*mut c_void, u32) -> Launch,
    record_box: unsafe extern "C" fn(*mut c_void, u32, RunResult),
    finish: unsafe extern "C" fn(*mut c_void, compiler::SubmitStep, u32, RunResult),
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Locked>() == 40 && align_of::<Locked>() == 4);
    assert!(offset_of!(Locked, usage) == 0 && offset_of!(Locked, buffers) == 32);
    assert!(offset_of!(Locked, reads_addresses) == 36 && offset_of!(Locked, pending) == 37);
    assert!(offset_of!(Locked, queued) == 38);
    assert!(size_of::<LaunchOps>() == 24 && align_of::<LaunchOps>() == 8);
    assert!(offset_of!(LaunchOps, select_box) == 0 && offset_of!(LaunchOps, record_box) == 8);
    assert!(offset_of!(LaunchOps, finish) == 16);
};

impl Locked {
    fn run<R>(self, boxes: u32, driver: Driver<'_, R>) -> Outcome {
        Dispatch {
            usage: self.usage,
            buffers: self.buffers,
            reads_addresses: self.reads_addresses,
            boxes,
        }
        .run(self.pending, self.queued, driver)
    }
}

use crate::compiler::pipeline::{self, Cache, Create};
use pectin_graphics_air::compiler::{Stage, Varyings};
use pectin_graphics_v3d::compiler::{now_ns, record_compute, record_setup};

/// # Safety
/// Supply a live creation context and a synchronous, non-unwinding driver.
/// A successful translation retains its shader until release or publication.
/// The kernel name is a live C string. Dump borrows a terminated path only
/// for this call and writes the original kernel bytes from the creation job.
/// The begin callback acquires the compiler lock and supplies a stage meeting
/// Stage::translate's contract. End releases that same lock on either outcome.
/// The creation job and analysis callbacks must meet the requirements of
/// analysis::Ops::scan for the newly translated template.
// SAFETY: Unique implementation of pectin_cs_create in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_create(
    ready: bool,
    context: *mut c_void,
    name: *const c_char,
    dump: unsafe extern "C" fn(*mut c_void, *const c_char),
    perform: unsafe extern "C" fn(*mut c_void, Create) -> bool,
    analysis: &crate::coarsen_ffi::analysis::Ops,
    begin: unsafe extern "C" fn(*mut c_void) -> Stage,
    end: unsafe extern "C" fn(),
) -> bool {
    pipeline::create(ready, |step| {
        if matches!(step, Create::Dump) {
            // SAFETY: Consume the environment pointer immediately. The
            // creation job keeps the kernel name alive throughout.
            let dir = unsafe { getenv(c"MFCS_DUMP".as_ptr()) };
            if !dir.is_null() {
                // SAFETY: The requested dump has a terminated kernel name.
                let kernel = unsafe { CStr::from_ptr(name) };
                if let Some(serial) = pipeline::dump_serial(kernel.to_bytes()) {
                    let mut path = [0; 512];
                    // SAFETY: Preserve snprintf's bounded path truncation.
                    // The native writer retains no pointer to this buffer.
                    unsafe {
                        snprintf(
                            path.as_mut_ptr(),
                            path.len(),
                            c"%s/%03d-%s.bc".as_ptr(),
                            dir,
                            serial,
                            name,
                        );
                        dump(context, path.as_ptr());
                    }
                }
            }
            return true;
        }
        if matches!(step, Create::Translate) {
            let mut varyings = Varyings::default();
            // SAFETY: Allocate has installed a private pipeline. Acquire
            // the lock before timing translation into its exclusive fields.
            let stage = unsafe { begin(context) };
            let start = now_ns();
            // SAFETY: The creation job retains all inputs and the local
            // varying table is independent of the new pipeline and log.
            let ok = unsafe { stage.translate(&mut varyings) };
            record_setup(now_ns().wrapping_sub(start), 0);
            // SAFETY: The matching begin acquired this lock on this thread.
            unsafe { end() };
            return ok;
        }
        let scan = matches!(step, Create::Scan);
        // SAFETY: All operations use the caller's live context sequentially.
        let result = unsafe { perform(context, step) };
        if scan {
            // SAFETY: Translation has completed. The template is immutable
            // and the new pipeline's usage record is still unpublished.
            unsafe { analysis.scan(context) }
        } else {
            result
        }
    })
}

type NextVariant = unsafe extern "C" fn(*mut c_void, *mut bool) -> *const u8;
type CacheStep = unsafe extern "C" fn(*mut c_void, Cache, u32) -> bool;

/// # Safety
/// Hold the device lock over an exclusive, acyclic list of retired variants.
/// Each successful node lends its exclusive program through destruction.
/// Advance before releasing the current record. Callbacks cannot reenter.
// SAFETY: Sole implementation of pectin_cs_retire_variants in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_retire_variants(
    context: *mut c_void,
    next: NextVariant,
    device: *mut c_void,
    pipeline: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    release: unsafe extern "C" fn(*mut c_void),
) {
    // SAFETY: The cursor advances before either operation. Only a successful
    // variant owns a program and no submitted job still refers to it.
    unsafe {
        release_variants(context, next, |step, _| {
            match step {
                Cache::Destroy => pectin_graphics_v3d::compiler::release_compute_pipeline(
                    device,
                    pipeline(context),
                ),
                Cache::Free => release(context),
                _ => unreachable!(),
            }
            true
        })
    }
}

/// # Safety
/// Supply an exclusive cursor over the live, acyclic list. Advance before
/// releasing the selected record. Neither callback may retain the temporary
/// status pointer, unwind or reenter the compiler.
// SAFETY: Sole implementation of pectin_cs_release_variants in mfcs_dispatch.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_release_variants(
    context: *mut c_void,
    next: NextVariant,
    perform: CacheStep,
) {
    // SAFETY: The fixture owns the cursor and scripted cache callbacks.
    unsafe { release_variants(context, next, |step, serial| perform(context, step, serial)) }
}

/// # Safety
/// Advance the exclusive cursor before dropping the current node. The
/// caller releases each compiled program before freeing the node.
unsafe fn release_variants(
    context: *mut c_void,
    next: NextVariant,
    perform: impl FnMut(Cache, u32) -> bool,
) {
    pipeline::release(
        || {
            let mut compiled = false;
            // SAFETY: The callback saves the successor while the current record
            // is live. No key reference is formed across its destruction.
            let key = unsafe { next(context, &mut compiled) };
            (!key.is_null()).then_some(compiled)
        },
        perform,
    );
}

#[repr(C)]
struct Backend {
    ops: *const c_void,
    backend: *mut c_void,
    device: *mut c_void,
    scratch: *mut *mut pectin_graphics_layout::transfer::Buffer,
    connection: u32,
    supplied: bool,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Backend>() == 40 && align_of::<Backend>() == 8);
    assert!(offset_of!(Backend, ops) == 0 && offset_of!(Backend, backend) == 8);
    assert!(offset_of!(Backend, device) == 16 && offset_of!(Backend, scratch) == 24);
    assert!(offset_of!(Backend, connection) == 32 && offset_of!(Backend, supplied) == 36);
};

/// # Safety
/// Hold the compiler lock over the device, scratch slot and old pending queue.
/// Supply either a matching backend and immutable operations table or exclusive
/// IOKit client storage with a borrowed connection. Keep the backend, connection
/// and any log live while the device uses them. Callbacks must return normally
/// without retaining the setup record or reentering the compiler.
// SAFETY: Sole implementation of pectin_cs_initialize in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_initialize(
    setup: &Backend,
    initialized: bool,
    ready: bool,
    begin: unsafe extern "C" fn(&Backend) -> *mut c_void,
    publish: unsafe extern "C" fn(&Backend, bool),
    scratch_failed: unsafe extern "C" fn(),
    cache: unsafe extern "C" fn(bool),
    queue: &pending::Ops,
) -> bool {
    use pectin_graphics_v3d::compiler as v3d;
    compiler::initialize(
        setup.supplied,
        initialized,
        ready,
        || {
            // SAFETY: The old device remains live through the drain and all
            // shadow releases. No new work can enter under the compiler lock.
            let pending = unsafe { Pending::locked(queue) };
            pending.drain();
            pending.cache().clear();
        },
        || {
            // SAFETY: Begin publishes the selected client and optional log
            // before probing. Explicit backends already own their connections.
            let ok = unsafe {
                let log = begin(setup);
                if setup.supplied {
                    v3d::initialize(setup.device, setup.ops, setup.backend)
                } else {
                    v3d::initialize_iokit(setup.device, setup.backend, setup.connection, log)
                }
            };
            if !ok {
                return false;
            }
            // SAFETY: The new device owns this mapped BO. Preserve its slot
            // even if mapping failed, as in finish_init_locked.
            unsafe {
                let bo = v3d::create_buffer(
                    setup.device,
                    compiler::SCRATCH_BYTES,
                    c"mfcs_scratch",
                    true,
                )
                .cast::<pectin_graphics_layout::transfer::Buffer>();
                *setup.scratch = bo;
                if bo.is_null() || (*bo).map.is_null() {
                    scratch_failed();
                    return false;
                }
            }
            true
        },
        // SAFETY: The native caller owns the status flags and diagnostic log.
        |ok| unsafe { publish(setup, ok) },
        // SAFETY: Only a successfully initialized borrowed device reaches
        // this point. Its cache retains a copy of the resolved directory.
        || unsafe { cache(v3d::use_user_cache(setup.device)) },
    )
}
