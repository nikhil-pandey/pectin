//! Synchronous Metal callbacks and value records from graphics/compiler/mfcs_dispatch.h.
#![allow(
    unsafe_code,
    reason = "C exports and the caller-owned compute submission callback"
)]

#[cfg(feature = "comparison")]
mod comparison;

use crate::compiler::{self, Plan, RunResult, Slice, WorkgroupBox};
use crate::pass_ffi::pending::{self, Pending};
use crate::shadow_ffi::storage::{Hold, Invalidation};
use core::ffi::c_void;

#[repr(C)]
struct Size {
    axis: [u32; 3],
}

const _: () = {
    assert!(size_of::<Size>() == 12 && align_of::<Size>() == 4);
    assert!(core::mem::offset_of!(Size, axis) == 0);
};

// SAFETY: Unique implementation of the value-only pectin_cs_plan ABI.
#[unsafe(no_mangle)]
extern "C" fn pectin_cs_plan(
    groups: Size,
    threads: Size,
    grid: Size,
    bounded: bool,
    retile_ok: bool,
    coarsen_ok: bool,
    has_barrier: bool,
) -> Plan {
    compiler::plan(
        groups.axis,
        threads.axis,
        bounded.then_some(grid.axis),
        retile_ok,
        coarsen_ok,
        has_barrier,
    )
}

type Submit = unsafe extern "C" fn(*mut c_void, Slice, *mut u64) -> bool;

#[repr(C)]
struct Launch {
    region: WorkgroupBox,
    physical: Size,
    us_per_wg: f32,
    peak_us: f32,
    uneven: bool,
    context: *mut c_void,
    submit: Submit,
    decay: extern "C" fn(f32, f32) -> f32,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Launch>() == 96 && align_of::<Launch>() == 8);
    assert!(offset_of!(Launch, region) == 0 && offset_of!(Launch, physical) == 44);
    assert!(offset_of!(Launch, us_per_wg) == 56 && offset_of!(Launch, peak_us) == 60);
    assert!(offset_of!(Launch, uneven) == 64 && offset_of!(Launch, context) == 72);
    assert!(offset_of!(Launch, submit) == 80 && offset_of!(Launch, decay) == 88);
};

/// # Safety
/// The caller must supply live, non-unwinding callbacks and a valid submission
/// context for this call. Submit writes the elapsed microseconds on success and
/// must not retain the time pointer. Decay must accept any two float values.
unsafe fn run_box(launch: Launch) -> RunResult {
    compiler::run(
        launch.region,
        launch.physical.axis,
        launch.uneven,
        launch.us_per_wg,
        launch.peak_us,
        |slice| {
            let mut us = 0;
            // SAFETY: The caller guarantees a live callback and context. The time
            // slot is aligned, exclusive and valid until this callback returns.
            let ok = unsafe { (launch.submit)(launch.context, slice, &mut us) };
            ok.then_some(us)
        },
        |old, top| (launch.decay)(old, top),
    )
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

// SAFETY: Unique scalar export declared in mfcs_dispatch.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_image_end(base: u32, width: u32, height: u32, bytes: u32) -> u32 {
    compiler::image_end(base, width, height, bytes)
}

/// # Safety
/// Lend the aligned, initialized length array in the variant key for the call.
// SAFETY: Unique definition matching mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_place(
    shared: u32,
    lengths: &[u16; compiler::BUFFERS],
) -> compiler::Placement {
    compiler::place(shared, lengths)
}

use crate::compiler::{Access, Usage};

// SAFETY: Unique value-only export matching mfcs_dispatch.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_cs_thread_limit(usage: Usage, advertised: bool) -> u32 {
    usage.thread_limit(advertised)
}

/// # Safety
/// Keep the locked dispatch context, 31 buffers, 16 textures and all planned
/// boxes live. The synchronous callback must not unwind or retain the context.
// SAFETY: Sole implementation of pectin_cs_preflight in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_preflight(
    usage: Usage,
    pending: bool,
    queued: bool,
    boxes: u32,
    context: *mut c_void,
    perform: unsafe extern "C" fn(*mut c_void, compiler::Preparation, u32, bool) -> bool,
) -> bool {
    usage.prepare(pending, queued, boxes, |step, index, read| {
        // SAFETY: Each step uses a bounded index into its corresponding array.
        unsafe { perform(context, step, index, read) }
    })
}
use core::ffi::{CStr, c_char};

// SAFETY: Sole value-only implementation of pectin_cs_usage in mfcs_dispatch.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_cs_usage(shared: u32, buffers: u32) -> Usage {
    Usage::new(shared, buffers)
}

/// # Safety
/// Pass the shader's exclusively borrowed, initialized usage record.
// SAFETY: Unique implementation matching mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_barriers(u: &mut Usage, found: bool, in_loop: bool, bad_jump: bool) {
    u.barriers(found, in_loop, bad_jump);
}

/// # Safety
/// Supply an exclusive initialized record, a valid access tag and either
/// a null name or a live immutable Mesa string terminated by NUL.
// SAFETY: Unique implementation matching mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_track(
    u: &mut Usage,
    access: Access,
    fixed: bool,
    index: u32,
    sampler: u32,
    name: *const c_char,
) {
    let name = if name.is_null() {
        &[][..]
    } else {
        // SAFETY: Mesa's static intrinsic name stays live throughout this call.
        unsafe { CStr::from_ptr(name) }.to_bytes()
    };
    u.track(access, fixed.then_some(index), sampler, name);
}

use crate::pass::Texture;
use crate::texture::{INLINE, SLOTS, Sampler};
use crate::texture_ffi::{bound_sampler, bound_texture, inline_samplers};
use core::mem::MaybeUninit;

use crate::compiler::variant::{self, Step, Variant};

/// # Safety
/// Supply a valid cleanup mode and an exclusive live compute shader. The
/// callback must apply each Mesa pass synchronously without retaining the
/// shader or unwinding, and report progress for the optimization passes.
// SAFETY: Unique implementation of pectin_cs_cleanup in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_cleanup(
    mode: variant::Cleanup,
    shader: *mut c_void,
    apply: unsafe extern "C" fn(*mut c_void, variant::CleanupPass) -> bool,
) {
    // SAFETY: The caller lends the shader for this sequence of passes.
    mode.run(|pass| unsafe { apply(shader, pass) });
}

/// # Safety
/// Supply a live, initialized texture key array for all MFCS_MAX_TEXTURES slots.
// SAFETY: Unique implementation of pectin_cs_forbidden in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_forbidden(
    formats: &[u8; crate::texture::SLOTS],
    exact: u32,
    writes: u32,
    raster: u32,
) -> u32 {
    variant::forbidden(formats, exact, writes, raster)
}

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

/// # Safety
/// Lend the aligned, initialized scratch cursor exclusively for the call.
/// No mapped storage or client pointers cross this boundary.
// SAFETY: Unique implementation of pectin_cs_buffer in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_buffer(
    scratch: &mut compiler::Scratch,
    bytes: u32,
    client: bool,
    offset: u32,
    size: u32,
    used: bool,
    written: bool,
) -> compiler::BufferBinding {
    scratch.bind(bytes, client, offset, size, used, written)
}

use crate::compiler::dispatch::{Buffer, Dispatch, Driver, Outcome};
use crate::shadow::JobView;
use crate::texture::tmu::Binding;
use crate::tmu_ffi::ComputeResources;

use crate::compiler::prepare::{self, VariantKey};
use crate::pass::Diagnostic;

// The C projection runs after group planning. Inactive imageblock fields
// are zero. Only kernels with dynamic buffers supply the two length arrays.
#[repr(C)]
struct Inputs {
    block: compiler::ImageBlock,
    shared: u32,
    mask: u32,
    bound: *const u32,
    required: *const u32,
    inline_count: *const u32,
    dimensions: *const [MaybeUninit<u8>; SLOTS],
    bits: *const [MaybeUninit<u64>; INLINE],
    textures: *const [MaybeUninit<Texture>; SLOTS],
    samplers: *const [MaybeUninit<Sampler>; SLOTS],
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Inputs>() == 96 && align_of::<Inputs>() == 8);
    assert!(offset_of!(Inputs, block) == 0 && offset_of!(Inputs, shared) == 28);
    assert!(offset_of!(Inputs, mask) == 32 && offset_of!(Inputs, bound) == 40);
    assert!(offset_of!(Inputs, required) == 48 && offset_of!(Inputs, inline_count) == 56);
    assert!(offset_of!(Inputs, dimensions) == 64 && offset_of!(Inputs, bits) == 72);
    assert!(offset_of!(Inputs, textures) == 80 && offset_of!(Inputs, samplers) == 88);
};

/// # Safety
/// A null usage means unavailable. Otherwise supply readable group counts
/// through the first zero. For nonempty work supply an initialized usage,
/// three local dimensions and either null or three grid dimensions. Keep
/// them and all projected inputs aligned, live and immutable through binding.
/// For each active slot, lend initialized memory sizes, binding flags and
/// bound descriptors with their AIR dimensions. Initialize the declared
/// inline sampler prefix. Keep the native context live, the zeroed diagnostic
/// exclusive and all callbacks synchronous and non-unwinding. Lock grants
/// the resources required by dispatch_locked. Until unlock the context may
/// read the plan and mutate the key's per-box fields. Unlock must drop both
/// pointers, release the compiler lock and report any native diagnostic.
/// After preparation, resources lends the first variant's complete unit
/// prefix, descriptor tables, initialized keys and zeroed exclusive scratch.
/// Only written buffers need handles. View may retain neither pointer.
// SAFETY: Sole implementation of pectin_cs_dispatch in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_dispatch(
    usage: *const Usage,
    groups: *const u32,
    local: *const [u32; 3],
    grid: *const [u32; 3],
    context: *mut c_void,
    inputs: unsafe extern "C" fn(*mut c_void) -> Inputs,
    half_to_float: extern "C" fn(u16) -> f32,
    lock: unsafe extern "C" fn(*mut c_void, *const Plan, *mut VariantKey) -> Locked,
    unlock: unsafe extern "C" fn(*mut c_void) -> bool,
    ops: &Operations,
    queue: &pending::Ops,
    access: unsafe extern "C" fn(
        *mut c_void,
        compiler::Preparation,
        u32,
        bool,
    ) -> crate::resources::Access,
    shadow: unsafe extern "C" fn(*mut c_void, u32) -> Hold,
    written: unsafe extern "C" fn(*mut c_void, u32) -> Invalidation,
    resources: unsafe extern "C" fn(*mut c_void) -> ComputeResources,
    view: unsafe extern "C" fn(*mut c_void, u32, &Binding, &mut JobView) -> bool,
    diagnostic: &mut Diagnostic,
) -> bool {
    prepare::dispatch(
        !usage.is_null(),
        // SAFETY: Read at most three counts, stopping at the first zero.
        |axis| unsafe { *groups.add(axis) },
        // SAFETY: Only a ready, nonempty request reaches these fields.
        || unsafe { (&*usage, *local, grid.as_ref().copied()) },
        |dispatch, key| {
            // SAFETY: A valid workgroup plan allows the native projection.
            let input = unsafe { inputs(context) };
            let memory = compiler::memory(
                input.block,
                *dispatch.local,
                input.shared,
                input.mask,
                // SAFETY: Only selected slots of the two live arrays are read.
                |slot| unsafe { (*input.bound.add(slot), *input.required.add(slot)) },
            );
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
                            bound_texture(&(*input.textures)[slot], &(*input.dimensions)[slot])
                        },
                        // SAFETY: Selected samplers have an initialized flag
                        // and valid ones provide the complete descriptor.
                        |slot| unsafe { bound_sampler(&(*input.samplers)[slot]) },
                        inline,
                    )
                },
                // SAFETY: Only the validated bound slot whose format or
                // layout failed is inspected. Missing bindings need no fields.
                |slot| unsafe { (*input.textures)[slot].assume_init_ref() },
            )
        },
        |plan, key| {
            // SAFETY: The immutable plan and exclusively borrowed key outlive
            // this entire sequence. The native job drops both at unlock.
            let locked = unsafe { lock(context, plan, key) };
            let upload = |used| {
                // SAFETY: Every box has compiled, so the first variant and
                // the zeroed parameter block are available under the lock.
                let mut inputs = unsafe { resources(context) };
                // SAFETY: Only the validated texture slots contribute parameters.
                unsafe { inputs.upload(used) };
                (inputs.count, inputs)
            };
            let select = |inputs: &ComputeResources, unit, used| {
                // SAFETY: Only compiled units below the validated count reach
                // this call, while the first variant and its keys are live.
                let binding = unsafe { inputs.binding(unit, used) };
                let mut output = JobView::default();
                // SAFETY: The driver copies the binding and writes only the
                // temporary view. Failure leaves its handle zero.
                let mips = unsafe { view(context, unit, &binding, &mut output) };
                (output, mips)
            };
            // SAFETY: The compiler lock covers the pending queue until unlock.
            let pending = unsafe { Pending::locked(queue) };
            let prepare = |step, index, read| {
                use compiler::Preparation::*;
                match step {
                    Drain => pending.drain(),
                    Buffer | Texture => {
                        // SAFETY: Only declared slots are projected. The native
                        // context retains the bindings during earlier waits.
                        pending.wait(unsafe { access(context, step, index, read) });
                    }
                    // SAFETY: The current box belongs to the live dispatch plan.
                    Compile => return unsafe { (ops.prepare)(context, step, index, read) },
                }
                true
            };
            let finish = |step, index, result| {
                use compiler::SubmitStep::*;
                match step {
                    // SAFETY: Each acquired slot transfers its pin or buffer once.
                    ReleaseShadow => unsafe {
                        pending.cache().release(shadow(context, index), true)
                    },
                    Invalidate => {
                        // SAFETY: Successful dispatch retains the writable textures.
                        let target = unsafe { written(context, index) };
                        if target.handle != 0 {
                            pending.cache().invalidate(target.handle, target.sid);
                        }
                    }
                    // SAFETY: Device timing, scratch arrays and diagnostics
                    // remain available through their final native use.
                    _ => unsafe { (ops.finish)(context, step, index, result) },
                }
            };
            // SAFETY: The lock protects all compiled variants and bindings.
            let result = unsafe {
                dispatch_locked(
                    locked,
                    plan.count,
                    context,
                    ops,
                    (prepare, finish),
                    upload,
                    select,
                )
            };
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
struct Operations {
    prepare: unsafe extern "C" fn(*mut c_void, compiler::Preparation, u32, bool) -> bool,
    buffer: unsafe extern "C" fn(*mut c_void, u32) -> Buffer,
    bind_buffer: unsafe extern "C" fn(*mut c_void, u32, compiler::BufferBinding),
    bind_storage: unsafe extern "C" fn(*mut c_void, u32),
    bind_used: unsafe extern "C" fn(*mut c_void) -> bool,
    bind_unit: unsafe extern "C" fn(*mut c_void, u32, u32, bool, u32) -> bool,
    publish: unsafe extern "C" fn(*mut c_void, u64, u32) -> bool,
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
    assert!(size_of::<Operations>() == 80 && align_of::<Operations>() == 8);
    assert!(offset_of!(Operations, prepare) == 0 && offset_of!(Operations, buffer) == 8);
    assert!(
        offset_of!(Operations, bind_buffer) == 16 && offset_of!(Operations, bind_storage) == 24
    );
    assert!(offset_of!(Operations, bind_used) == 32 && offset_of!(Operations, bind_unit) == 40);
    assert!(offset_of!(Operations, publish) == 48 && offset_of!(Operations, select_box) == 56);
    assert!(offset_of!(Operations, record_box) == 64 && offset_of!(Operations, finish) == 72);
};

/// # Safety
/// Hold the compiler lock and keep the immutable callback table, context,
/// selected descriptors, uploads and compiled variants live until return.
/// The callbacks run synchronously without unwinding. The parameter callback
/// reports the compiled unit count (at most 16). Each successful acquisition
/// retains its slot until the finish callback releases it exactly once.
/// The view callback must not retain its temporary output pointer. Each
/// selected box supplies a valid launch for run_box through record_box.
unsafe fn dispatch_locked<R>(
    locked: Locked,
    boxes: u32,
    context: *mut c_void,
    ops: &Operations,
    (prepare, finish): (
        impl Fn(compiler::Preparation, u32, bool) -> bool,
        impl Fn(compiler::SubmitStep, u32, RunResult),
    ),
    params: impl Fn(u32) -> (u32, R),
    view: impl Fn(&R, u32, u32) -> (JobView, bool),
) -> Outcome {
    let driver = Driver {
        prepare: &prepare,
        params: &params,
        // SAFETY: Only declared buffer slots are projected by the native reader.
        buffer: &|i| unsafe { (ops.buffer)(context, i) },
        // SAFETY: The same slot is still live. Scratch reserves each copy or clear.
        bind_buffer: &|i, binding| unsafe { (ops.bind_buffer)(context, i, binding) },
        // SAFETY: Only active, validated storage textures are requested.
        bind_storage: &|i| unsafe { (ops.bind_storage)(context, i) },
        // SAFETY: Called only for an address-reading pipeline with a live used list.
        bind_used: &|| unsafe { (ops.bind_used)(context) },
        view: &view,
        // SAFETY: The unit was just validated. Reuse an acquired slot or append one.
        bind_unit: &|u, slot, acquire, levels| unsafe {
            (ops.bind_unit)(context, u, slot, acquire, levels)
        },
        // SAFETY: Failed bindings publish zero units and a partial mask. The dispatch is live.
        publish: &|mask, units| unsafe { (ops.publish)(context, mask, units) },
        run_box: &|index| {
            // SAFETY: The selected variant and dispatch remain live until
            // record_box, including when a slice fails to submit.
            let result = unsafe { run_box((ops.select_box)(context, index)) };
            // SAFETY: Update this variant before another box may select it.
            unsafe { (ops.record_box)(context, index, result) };
            result
        },
        finish: &finish,
    };
    Dispatch {
        usage: locked.usage,
        buffers: locked.buffers,
        reads_addresses: locked.reads_addresses,
        boxes,
    }
    .run(locked.pending, locked.queued, driver)
}

use crate::compiler::pipeline::{self, Cache, Create};

/// # Safety
/// Supply a live creation context and a synchronous, non-unwinding driver.
/// A successful translation retains its shader until release or publication.
// SAFETY: Unique implementation of pectin_cs_create in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_create(
    ready: bool,
    context: *mut c_void,
    perform: unsafe extern "C" fn(*mut c_void, Create) -> bool,
) -> bool {
    // SAFETY: All operations use the caller's live context sequentially.
    pipeline::create(ready, |step| unsafe { perform(context, step) })
}

type NextVariant = unsafe extern "C" fn(*mut c_void, *mut bool) -> *const u8;
type CacheStep = unsafe extern "C" fn(*mut c_void, Cache, u32) -> bool;

/// # Safety
/// Lend the initialized key and exclusively control the pipeline's list until
/// return. Each non-null cursor result must reference a complete, immutable
/// variant_key and report its status through the temporary output without
/// retaining it. Callbacks are synchronous and must not unwind. Keep the
/// inserted node live even on failure, and transfer the clone only at Compile.
// SAFETY: Unique implementation of pectin_cs_get_variant in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_get_variant(
    key: &pipeline::Key,
    count: u32,
    context: *mut c_void,
    next: NextVariant,
    perform: CacheStep,
    describe: unsafe extern "C" fn(*mut c_void) -> Variant,
    apply: unsafe extern "C" fn(*mut c_void, Step) -> bool,
) -> bool {
    pipeline::request(
        key,
        count,
        || {
            let mut compiled = false;
            // SAFETY: The exclusive cursor returns a live key or null at list
            // end. The status slot is writable for this one callback.
            let candidate = unsafe {
                next(context, &mut compiled)
                    .cast::<pipeline::Key>()
                    .as_ref()
            }?;
            Some((candidate, compiled))
        },
        // SAFETY: Acquisition steps retain the node and transfer its clone once.
        |step, serial| unsafe { perform(context, step, serial) },
        // SAFETY: Lowering completed and populated the variant description.
        || unsafe { describe(context) },
        // SAFETY: Only the active, exclusively owned clone is modified.
        |step| unsafe { apply(context, step) },
    )
}

/// # Safety
/// Supply an exclusive cursor over the live, acyclic list. Advance before
/// releasing the selected record. Neither callback may retain the temporary
/// status pointer, unwind or reenter the compiler.
// SAFETY: Sole implementation of pectin_cs_release_variants in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_release_variants(
    context: *mut c_void,
    next: NextVariant,
    perform: CacheStep,
) {
    pipeline::release(
        || {
            let mut compiled = false;
            // SAFETY: The callback saves the successor while the current record
            // is live. No key reference is formed across its destruction.
            let key = unsafe { next(context, &mut compiled) };
            (!key.is_null()).then_some(compiled)
        },
        // SAFETY: Only successfully compiled records own a hardware pipeline.
        // Every record is freed once, after its last use.
        |step, serial| unsafe { perform(context, step, serial) },
    );
}

/// # Safety
/// Hold the compiler lock through all synchronous calls. The callback must
/// not retain the stack context or unwind. The supplied backend and operations
/// table must remain valid while the native device retains them.
// SAFETY: Sole implementation of pectin_cs_initialize in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_initialize(
    supplied: bool,
    initialized: bool,
    ready: bool,
    context: *mut c_void,
    perform: unsafe extern "C" fn(*mut c_void, compiler::Setup) -> bool,
    queue: &pending::Ops,
) -> bool {
    compiler::initialize(supplied, initialized, ready, |step| {
        // SAFETY: The wrapper holds the compiler lock throughout setup and
        // retains the old device until the queue and cache have been cleared.
        let pending = unsafe { Pending::locked(queue) };
        match step {
            compiler::Setup::Drain => pending.drain(),
            compiler::Setup::ClearShadows => pending.cache().clear(),
            // SAFETY: Setup owns the context until the final status update.
            _ => return unsafe { perform(context, step) },
        }
        true
    })
}
