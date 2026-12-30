//! Private records and exports for graphics/compiler/mfcs_texture.h.
#![allow(
    unsafe_code,
    reason = "C exports for native shader lowering and binding"
)]

use crate::pass::Texture;
#[cfg(feature = "comparison")]
use crate::texture::format::{self, Format};
use crate::texture::{self, Key, Sampler};
#[cfg(feature = "comparison")]
use crate::texture::{SLOTS, State};
use core::mem::MaybeUninit;
#[cfg(feature = "comparison")]
use core::ptr;

// SAFETY: Unique implementation of pectin_texture_format. The returned
// descriptor belongs to the immutable static catalog for the image lifetime.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
extern "C" fn pectin_texture_format(metal: u32) -> *const Format {
    format::lookup(metal).map_or(ptr::null(), ptr::from_ref)
}

// SAFETY: Unique implementation of pectin_texture_slot. As above, callers
// may only read this descriptor, and never free it.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
extern "C" fn pectin_texture_slot(key: u8) -> *const Format {
    format::from_key(key).map_or(ptr::null(), ptr::from_ref)
}

// SAFETY: Unique value-only implementation of pectin_texture_target.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
extern "C" fn pectin_texture_target(metal: u32) -> u8 {
    format::target(metal).unwrap_or(format::UNSUPPORTED)
}

// SAFETY: Unique value-only implementation of pectin_texture_swizzle.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
extern "C" fn pectin_texture_swizzle(swizzle: u32) -> u32 {
    texture::normalize(swizzle)
}

// SAFETY: Unique value-only implementation of pectin_sampler_key.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
extern "C" fn pectin_sampler_key(sampler: Sampler) -> Key {
    Key::bound(sampler)
}

// AIR packs the two LOD clamps as half floats. Use Mesa's conversion for
// both fields, including NaNs and subnormals.
fn inline_key(bits: u64, half_to_float: extern "C" fn(u16) -> f32) -> Key {
    let lo = half_to_float((bits >> 24) as u16);
    let hi = half_to_float((bits >> 40) as u16);
    Key::inline(bits, lo, hi)
}

// SAFETY: Unique comparison export of the production inline sampler decoder.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
extern "C" fn pectin_sampler_inline(bits: u64, half_to_float: extern "C" fn(u16) -> f32) -> Key {
    inline_key(bits, half_to_float)
}

// SAFETY: Unique value-only implementation of pectin_sampler_state.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
extern "C" fn pectin_sampler_state(key: Key, present: bool, channels: u32, swizzle: u32) -> State {
    key.state(present, channels.to_ne_bytes(), swizzle)
}

/// # Safety
/// All four arrays must be live, initialized, aligned, pairwise disjoint and
/// contain at least 16 entries. The caller grants exclusive access to each
/// variant array and immutable access to the stage mask array for this call.
// SAFETY: Unique implementation of pectin_texture_canonicalize in mfcs_texture.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_texture_canonicalize(
    textures: &mut [u8; SLOTS],
    swizzles: &mut [u32; SLOTS],
    samplers: &mut [Key; SLOTS],
    texture_mask: u32,
    sampler_mask: u32,
    texture_samplers: &[u32; SLOTS],
    raster_mask: u32,
) {
    texture::canonicalize(
        textures,
        swizzles,
        samplers,
        texture_mask,
        sampler_mask,
        texture_samplers,
        raster_mask,
    );
}

/// # Safety
/// Supply a selected slot with an initialized handle and, for a nonzero
/// handle, an initialized descriptor.
pub(crate) unsafe fn selected_texture(texture: &MaybeUninit<Texture>) -> Option<&Texture> {
    // SAFETY: Only the handle is required for an unbound texture.
    if unsafe { (*texture.as_ptr()).handle } == 0 {
        return None;
    }
    // SAFETY: Bound slots supply the complete descriptor.
    Some(unsafe { texture.assume_init_ref() })
}

/// # Safety
/// Supply a selected slot as for selected_texture and initialize the AIR
/// dimension when the texture is bound.
pub(crate) unsafe fn bound_texture<'a>(
    texture: &'a MaybeUninit<Texture>,
    dimension: &MaybeUninit<u8>,
) -> Option<(&'a Texture, u8)> {
    // SAFETY: This slot is selected and supplies a descriptor if bound.
    let texture = unsafe { selected_texture(texture) }?;
    // SAFETY: The slot is bound, so its dimension is initialized.
    Some((texture, unsafe { dimension.assume_init() }))
}

/// # Safety
/// Supply a selected sampler with an initialized validity flag and a
/// complete descriptor if valid.
pub(crate) unsafe fn bound_sampler(sampler: &MaybeUninit<Sampler>) -> Option<Sampler> {
    // SAFETY: The validity flag is initialized even if no sampler is bound.
    if unsafe { (*sampler.as_ptr()).valid } == 0 {
        return None;
    }
    // SAFETY: Valid samplers have complete descriptors.
    Some(unsafe { sampler.assume_init() })
}

/// # Safety
/// Initialize the first min(count, INLINE) words.
pub(crate) unsafe fn inline_samplers(
    words: &[MaybeUninit<u64>; texture::INLINE],
    count: u32,
    half_to_float: extern "C" fn(u16) -> f32,
) -> impl Iterator<Item = Key> {
    words.iter().take(count as usize).map(move |bits| {
        // SAFETY: Iteration is bounded by the declared prefix and array length.
        inline_key(unsafe { bits.assume_init() }, half_to_float)
    })
}
