//! Copied texture records and indirect stream cursor for native/fixed_texture.h.
#![allow(unsafe_code, reason = "native/fixed_texture.h exports")]

use crate::fixed_draw::Stream;
use crate::fixed_texture::{self, Sampler, Surface, Texture};
use crate::transfer::TfuJob;
use core::mem::offset_of;

const _: () = {
    assert!(size_of::<Texture>() == 20 && align_of::<Texture>() == 4);
    assert!(offset_of!(Texture, width) == 0 && offset_of!(Texture, height) == 4);
    assert!(offset_of!(Texture, last_level) == 8 && offset_of!(Texture, rows) == 12);
    assert!(offset_of!(Texture, xor_rows) == 16);
    assert!(size_of::<Surface>() == 8 && align_of::<Surface>() == 4);
    assert!(offset_of!(Surface, base) == 0 && offset_of!(Surface, bytes) == 4);
    assert!(size_of::<Sampler>() == 28 && align_of::<Sampler>() == 4);
    assert!(offset_of!(Sampler, record) == 0 && offset_of!(Sampler, used) == 12);
    assert!(offset_of!(Sampler, filter) == 16 && offset_of!(Sampler, max_lod) == 20);
    assert!(offset_of!(Sampler, wrap) == 24 && offset_of!(Sampler, nearest) == 25);
    assert!(offset_of!(Sampler, mip_nearest) == 26 && offset_of!(Sampler, anisotropy) == 27);
};

// SAFETY: Unique native/fixed_texture.h entry with copied dimensions.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_fixed_texture(width: u32, height: u32, level: u32) -> Texture {
    Texture::new(width, height, level)
}

// SAFETY: Unique native/fixed_texture.h entry with copied dimensions.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_fixed_mip_count(width: u32, height: u32) -> u32 {
    fixed_texture::mip_count(width, height)
}

// SAFETY: Unique native/fixed_texture.h entry. Allocation stays native.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_fixed_surface(texture: Texture) -> Surface {
    texture.surface()
}

// SAFETY: Unique native/fixed_texture.h entry. GPU addresses are integer fields.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_fixed_transfer(
    texture: Texture,
    source: u32,
    destination: u32,
    pitch: u32,
) -> TfuJob {
    texture.transfer(source, destination, pitch)
}

// SAFETY: Unique native/fixed_texture.h entry. No mapped storage crosses the ABI.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_fixed_sampler(
    stream: Stream,
    texture: Texture,
    linear: bool,
    clamp: bool,
) -> Sampler {
    texture.sampler(stream, linear, clamp)
}
