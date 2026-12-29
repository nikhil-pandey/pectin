//! Direct calls to the dispatch components for the C comparison workloads.

use super::{JobView, Launch, Locked, Operations, Outcome, Size, Submit, Usage, compiler, variant};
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
        decay,
    };
    // SAFETY: The comparison keeps its simulated dispatch live until return.
    unsafe { super::run_box(launch) }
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
    params: unsafe extern "C" fn(*mut c_void, u32) -> u32,
    view: unsafe extern "C" fn(*mut c_void, u32, u32, &mut JobView) -> bool,
) -> Outcome {
    let locked = Locked {
        usage,
        buffers,
        reads_addresses,
        pending,
        queued,
    };
    // SAFETY: Both callbacks use the live comparison context. The view slot
    // is initialized, exclusive and borrowed only during the callback.
    unsafe {
        super::dispatch_locked(
            locked,
            boxes,
            context,
            ops,
            (
                |step, index, read| (ops.prepare)(context, step, index, read),
                |step, index, result| (ops.finish)(context, step, index, result),
            ),
            |used| (params(context, used), ()),
            |(), unit, used| {
                let mut output = JobView::default();
                let mips = view(context, unit, used, &mut output);
                (output, mips)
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
