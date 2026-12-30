//! Direct calls to the dispatch components for the C comparison workloads.

use super::{JobView, Launch, Locked, Outcome, Size, Submit, Usage, compiler, variant};
use super::{VariantKey, cache};
use crate::compiler::pipeline;
use crate::compiler::variant::{Step, Variant};
use crate::compiler::{Access, Plan};
use crate::pass::Texture;
use crate::texture::{INLINE, Key, SLOTS, Sampler, StageKey};
use crate::texture_ffi::{bound_sampler, bound_texture, inline_samplers};
use core::ffi::c_void;
use core::ffi::{CStr, c_char};
use core::mem::MaybeUninit;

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

/// # Safety
/// The comparison's callback owns its trace and simulates the scan result.
/// It may neither retain temporaries nor unwind.
// SAFETY: Sole comparison entry for the pipeline creation sequence.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_cs_create(
    ready: bool,
    context: *mut c_void,
    perform: unsafe extern "C" fn(*mut c_void, pipeline::Create) -> bool,
) -> bool {
    // SAFETY: The trace remains exclusive throughout the sequence.
    pipeline::create(ready, |step| unsafe { perform(context, step) })
}

/// # Safety
/// Keep the simulated dispatch and elapsed-time callback live until
/// submission returns. The callback cannot retain the output or unwind.
pub(super) unsafe fn submit_slice(launch: &Launch, slice: compiler::Slice) -> Option<u64> {
    let submit = launch.submit?;
    let mut us = 0;
    // SAFETY: The fixture owns its context and writes to the exclusive
    // time slot only during this synchronous call.
    let ok = unsafe { submit(launch.context, slice, &mut us) };
    ok.then_some(us)
}

/// # Safety
/// Supply the synchronous submission context and callbacks required by submit_slice.
// SAFETY: Sole implementation of the comparison ABI in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_run(
    region: compiler::WorkgroupBox,
    physical: Size,
    uneven: bool,
    us_per_wg: f32,
    peak_us: f32,
    submit: Submit,
    context: *mut c_void,
    decay: extern "C" fn(f32, f32) -> f32,
) -> compiler::RunResult {
    let launch = Launch {
        region,
        physical,
        us_per_wg,
        peak_us,
        uneven,
        context,
        submit: Some(submit),
        device: core::ptr::null_mut(),
        last_us: None,
    };
    super::run_box(
        launch,
        // SAFETY: The comparison keeps its simulated dispatch live until return.
        |launch, slice| unsafe { submit_slice(launch, slice) },
        |old, top| decay(old, top),
    )
}

#[repr(C)]
struct Operations {
    buffer: unsafe extern "C" fn(*mut c_void, u32) -> compiler::dispatch::Buffer,
    bind_buffer: unsafe extern "C" fn(*mut c_void, u32, compiler::BufferBinding),
    bind_used: unsafe extern "C" fn(*mut c_void) -> bool,
    publish: unsafe extern "C" fn(*mut c_void, u64, u32) -> bool,
    select_box: unsafe extern "C" fn(*mut c_void, u32) -> Launch,
    record_box: unsafe extern "C" fn(*mut c_void, u32, compiler::RunResult),
    finish: unsafe extern "C" fn(*mut c_void, compiler::SubmitStep, u32, compiler::RunResult),
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Operations>() == 56 && align_of::<Operations>() == 8);
    assert!(offset_of!(Operations, buffer) == 0 && offset_of!(Operations, bind_buffer) == 8);
    assert!(offset_of!(Operations, bind_used) == 16);
    assert!(offset_of!(Operations, publish) == 24 && offset_of!(Operations, select_box) == 32);
    assert!(offset_of!(Operations, record_box) == 40 && offset_of!(Operations, finish) == 48);
};

/// # Safety
/// Supply an exclusive context and live synchronous fixture operations.
/// All selected slots and box launches remain live through their matching callbacks.
// SAFETY: Sole implementation of the comparison ABI in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_dispatch_locked(
    usage: Usage,
    buffers: u32,
    reads_addresses: bool,
    pending: bool,
    queued: bool,
    boxes: u32,
    context: *mut c_void,
    ops: &Operations,
    prepare: unsafe extern "C" fn(*mut c_void, compiler::Preparation, u32, bool) -> bool,
    storage: unsafe extern "C" fn(*mut c_void, u32),
    params: unsafe extern "C" fn(*mut c_void, u32) -> u32,
    view: unsafe extern "C" fn(*mut c_void, u32, u32, &mut JobView) -> bool,
    bind: unsafe extern "C" fn(*mut c_void, u32, u32, bool, u32) -> bool,
) -> Outcome {
    let locked = Locked {
        usage,
        buffers,
        reads_addresses,
        pending,
        queued,
    };
    // SAFETY: Callbacks use the live comparison context. The view slot
    // is initialized, exclusive and borrowed only during the callback.
    unsafe {
        locked.run(
            boxes,
            super::Driver {
                prepare: &mut |step, index, read| prepare(context, step, index, read),
                params: &|used| (params(context, used), ()),
                buffer: &|(), index| (ops.buffer)(context, index),
                bind_buffer: &|(), index, binding| (ops.bind_buffer)(context, index, binding),
                bind_storage: &|(), index| storage(context, index),
                bind_used: &|()| (ops.bind_used)(context),
                bind_units: &|(), count, used, shadows| {
                    super::bind_units(
                        count,
                        shadows,
                        |unit| {
                            let mut output = JobView::default();
                            let mips = view(context, unit, used, &mut output);
                            Some((output, mips, ()))
                        },
                        |unit, slot, acquire, levels, ()| {
                            bind(context, unit, slot, acquire, levels)
                        },
                    )
                },
                publish: &|(), mask, units| (ops.publish)(context, mask, units),
                run_box: &|index| {
                    let launch = (ops.select_box)(context, index);
                    let result = super::run_box(
                        launch,
                        |job, slice| submit_slice(job, slice),
                        compiler::decay,
                    );
                    (ops.record_box)(context, index, result);
                    result
                },
                finish: &|step, index, result| (ops.finish)(context, step, index, result),
            },
        )
    }
}

/// # Safety
/// Both arrays must be readable for the duration of the call at each
/// active slot. Inactive slots need not have been initialized.
// SAFETY: Unique definition matching mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_memory(
    block: compiler::ImageBlock,
    threads: Size,
    shared: u32,
    mask: u32,
    bound: *const u32,
    required: *const u32,
) -> compiler::Memory {
    compiler::memory(block, threads.axis, shared, mask, |slot| {
        // SAFETY: Only active slots below MFCS_MAX_TG_BUFFERS are queried.
        unsafe { (*bound.add(slot), *required.add(slot)) }
    })
}

/// # Safety
/// Lend aligned, immutable input arrays, the initialized usage record, and the
/// original dispatch dimensions. Each selected slot needs a handle or validity
/// flag. Bound descriptors and their AIR dimensions must be initialized. Supply
/// the declared inline prefix (at most eight words). Lend the three
/// disjoint, initialized output arrays exclusively until return.
// SAFETY: Sole implementation of pectin_cs_stage_key in mfcs_texture.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_stage_key(
    usage: &Usage,
    groups: &[u32; 3],
    local: &[u32; 3],
    grid: Option<&[u32; 3]>,
    inline_count: u32,
    dimensions: &[MaybeUninit<u8>; SLOTS],
    inline_bits: &[MaybeUninit<u64>; INLINE],
    textures: &[MaybeUninit<Texture>; SLOTS],
    samplers: &[MaybeUninit<Sampler>; SLOTS],
    formats: &mut [u8; SLOTS],
    swizzles: &mut [u32; SLOTS],
    keys: &mut [Key; SLOTS + INLINE],
    half_to_float: extern "C" fn(u16) -> f32,
) -> variant::KeyStatus {
    // SAFETY: The caller supplies the declared prefix until return.
    let inline = unsafe { inline_samplers(inline_bits, inline_count, half_to_float) };
    StageKey {
        formats,
        swizzles,
        samplers: keys,
    }
    .compute(
        variant::Dispatch {
            usage,
            groups,
            local,
            grid,
        },
        // SAFETY: Only selected slots reach these readers. Bound slots are initialized.
        |slot| unsafe { bound_texture(&textures[slot], &dimensions[slot]) },
        // SAFETY: The selected flag and any valid sampler are initialized.
        |slot| unsafe { bound_sampler(&samplers[slot]) },
        inline,
    )
}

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

type NextVariant = unsafe extern "C" fn(*mut c_void, *mut bool) -> *const u8;
type CacheStep = unsafe extern "C" fn(*mut c_void, pipeline::Cache, u32) -> bool;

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
            // SAFETY: The fixture owns the cursor and saves the successor.
            let key = unsafe { next(context, &mut compiled) };
            (!key.is_null()).then_some(((), (), compiled))
        },
        |()| {
            // SAFETY: This successful node is still the selected record.
            unsafe { perform(context, pipeline::Cache::Destroy, 0) };
        },
        |()| {
            // SAFETY: The fixture can now free its selected record.
            unsafe { perform(context, pipeline::Cache::Free, 0) };
        },
    );
}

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
        || {
            // SAFETY: Lowering initialized the description. Only the active
            // clone is modified by the synchronous preparation steps.
            unsafe { describe(context).prepare(|step| apply(context, step)) }
        },
    )
}

/// # Safety
/// Supply the same private cursor and live native clone as for dispatch.
// SAFETY: Unique entry for the variant_nir comparison in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_compare_variant(
    key: &VariantKey,
    request: cache::Request,
    ops: &cache::Ops,
) -> bool {
    // SAFETY: The comparison owns its pipeline and result slot exclusively.
    unsafe { request.resolve(key, ops) }
}
