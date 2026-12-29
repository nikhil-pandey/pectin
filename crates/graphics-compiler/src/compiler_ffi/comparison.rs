//! Direct calls to the dispatch components for the C comparison workloads.

use super::{Size, Usage, compiler, variant};
use crate::pass::Texture;
use crate::texture::{INLINE, Key, SLOTS, Sampler, StageKey};
use crate::texture_ffi::{bound_sampler, bound_texture, inline_samplers};
use core::mem::MaybeUninit;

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
/// the declared inline prefix (at most eight words) and a synchronous, non-unwinding
/// decoder that fills the temporary key without retaining it. Lend the three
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
    decode: unsafe extern "C" fn(u64, &mut Key),
) -> variant::KeyStatus {
    // SAFETY: The caller supplies the declared prefix and decoder until return.
    let inline = unsafe { inline_samplers(inline_bits, inline_count, decode) };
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
