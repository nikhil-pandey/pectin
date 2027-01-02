//! Selected texture and sampler descriptors from graphics/compiler/mfcs.h.
#![allow(
    unsafe_code,
    reason = "Borrow only initialized fields of the Metal stage bindings"
)]

use crate::pass::Texture;
use crate::texture::{self, Key, Sampler};
use core::mem::MaybeUninit;

#[cfg(test)]
pub(crate) mod parity;

// AIR packs the two LOD clamps as half floats. Use Mesa's conversion for
// both fields, including NaNs and subnormals.
fn inline_key(bits: u64, half_to_float: impl Fn(u16) -> f32) -> Key {
    let lo = half_to_float((bits >> 24) as u16);
    let hi = half_to_float((bits >> 40) as u16);
    Key::inline(bits, lo, hi)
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
    half_to_float: impl Fn(u16) -> f32,
) -> impl Iterator<Item = Key> {
    words.iter().take(count as usize).map(move |bits| {
        // SAFETY: Iteration is bounded by the declared prefix and array length.
        inline_key(unsafe { bits.assume_init() }, &half_to_float)
    })
}
