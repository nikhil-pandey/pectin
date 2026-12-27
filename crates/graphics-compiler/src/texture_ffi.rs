//! Private records and exports for graphics/compiler/mfcs_texture.h.
#![allow(
    unsafe_code,
    reason = "C exports for native shader lowering and binding"
)]

use crate::texture::format::{self, Format};
use crate::texture::{self, Key, SLOTS, Sampler, State};
use core::ptr;

// SAFETY: Unique implementation of pectin_texture_format. The returned
// descriptor belongs to the immutable static catalog for the image lifetime.
#[unsafe(no_mangle)]
extern "C" fn pectin_texture_format(metal: u32) -> *const Format {
    format::lookup(metal).map_or(ptr::null(), ptr::from_ref)
}

// SAFETY: Unique implementation of pectin_texture_slot. As above, callers
// may only read this descriptor, and never free it.
#[unsafe(no_mangle)]
extern "C" fn pectin_texture_slot(key: u8) -> *const Format {
    format::from_key(key).map_or(ptr::null(), ptr::from_ref)
}

// SAFETY: Unique value-only implementation of pectin_texture_target.
#[unsafe(no_mangle)]
extern "C" fn pectin_texture_target(metal: u32) -> u8 {
    format::target(metal).unwrap_or(format::UNSUPPORTED)
}

// SAFETY: Unique value-only implementation of pectin_texture_swizzle.
#[unsafe(no_mangle)]
extern "C" fn pectin_texture_swizzle(swizzle: u32) -> u32 {
    texture::normalize(swizzle)
}

// SAFETY: Unique value-only implementation of pectin_sampler_key.
#[unsafe(no_mangle)]
extern "C" fn pectin_sampler_key(sampler: Sampler) -> Key {
    Key::bound(sampler)
}

// SAFETY: Unique value-only implementation of pectin_sampler_inline.
#[unsafe(no_mangle)]
extern "C" fn pectin_sampler_inline(bits: u64, lo: f32, hi: f32) -> Key {
    Key::inline(bits, lo, hi)
}

// SAFETY: Unique value-only implementation of pectin_sampler_state.
#[unsafe(no_mangle)]
extern "C" fn pectin_sampler_state(key: Key, present: bool, channels: u32, swizzle: u32) -> State {
    key.state(present, channels.to_ne_bytes(), swizzle)
}

/// # Safety
/// All four arrays must be live, initialized, aligned, pairwise disjoint and
/// contain at least 16 entries. The caller grants exclusive access to each
/// variant array and immutable access to the stage mask array for this call.
// SAFETY: Unique implementation of pectin_texture_canonicalize in mfcs_texture.h.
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
