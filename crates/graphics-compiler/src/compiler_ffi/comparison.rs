//! Direct calls to the dispatch components for the C comparison workloads.

use super::{CacheStep, NextVariant, Plan, VariantKey, cache};
use super::{JobView, Launch, Locked, Operations, Outcome, Size, Submit, Usage, compiler, variant};
use crate::compiler::pipeline;
use crate::compiler::variant::{Step, Variant};
use crate::pass::Texture;
use crate::texture::{INLINE, Key, SLOTS, Sampler, StageKey};
use crate::texture_ffi::{bound_sampler, bound_texture, inline_samplers};
use core::ffi::c_void;
use core::mem::MaybeUninit;

/// # Safety
/// Supply the synchronous submission context and callbacks required by run_box.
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
        submit,
    };
    // SAFETY: The comparison keeps its simulated dispatch live until return.
    unsafe { super::run_box(launch, |old, top| decay(old, top)) }
}

/// # Safety
/// Supply an exclusive context and live operations as for dispatch_locked.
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
        super::dispatch_locked(
            locked,
            boxes,
            (context, ops),
            (
                |step, index, read| prepare(context, step, index, read),
                |step, index, result| (ops.finish)(context, step, index, result),
            ),
            |used| (params(context, used), ()),
            |(), index| storage(context, index),
            |(), count, used, shadows| {
                super::bind_units(
                    count,
                    shadows,
                    |unit| {
                        let mut output = JobView::default();
                        let mips = view(context, unit, used, &mut output);
                        Some((output, mips, ()))
                    },
                    |unit, slot, acquire, levels, ()| bind(context, unit, slot, acquire, levels),
                )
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
