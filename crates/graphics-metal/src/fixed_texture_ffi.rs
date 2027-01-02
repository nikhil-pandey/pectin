//! Fixed textures from graphics/metal/renderer/texture.h and native/fixed_texture.h
//! at be735a47. Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
//! State layouts follow Mesa 26.3.2 src/broadcom/cle/{v3d_packet.xml,gen_pack_header.py}.
//! Copyright (C) 2016 Intel Corporation
//! Copyright (C) 2016 Broadcom
//! SPDX-License-Identifier: MIT
//! See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.
use super::{Renderer, client};
use crate::fixed_texture::{self, Surface, Texture};
use core::mem::offset_of;

const _: () = {
    assert!(size_of::<Texture>() == 20 && align_of::<Texture>() == 4);
    assert!(offset_of!(Texture, width) == 0 && offset_of!(Texture, height) == 4);
    assert!(offset_of!(Texture, last_level) == 8 && offset_of!(Texture, rows) == 12);
    assert!(offset_of!(Texture, xor_rows) == 16);
    assert!(size_of::<Surface>() == 8 && align_of::<Surface>() == 4);
    assert!(offset_of!(Surface, base) == 0 && offset_of!(Surface, bytes) == 4);
};

// SAFETY: Unique native/fixed_texture.h entry with copied dimensions.
#[unsafe(no_mangle)]
extern "C" fn pectin_texture(width: u32, height: u32, level: u32) -> Texture {
    Texture::new(width, height, level)
}

// SAFETY: Unique native/fixed_texture.h entry with copied dimensions.
#[unsafe(no_mangle)]
extern "C" fn pectin_mip_count(width: u32, height: u32) -> u32 {
    fixed_texture::mip_count(width, height)
}

// SAFETY: Unique native/fixed_texture.h entry. Allocation stays native.
#[unsafe(no_mangle)]
extern "C" fn pectin_surface(texture: Texture) -> Surface {
    texture.surface()
}

const SUBMIT_TFU: u32 = 4;

record!(TextureState, TEXTURE_SHADER_STATE, 96,
    pad: u32 => 0,
    texture_base_pointer_cr: u32 => 4,
    texture_base_pointer_cb: u32 => 8,
    chroma_offset_y: u32 => 12,
    chroma_offset_x: u32 => 16,
    uif_xor_disable: bool => 20,
    level_0_is_strictly_uif: bool => 21,
    level_0_xor_enable: bool => 22,
    level_0_ub_pad: u32 => 24,
    base_level: u32 => 28,
    max_level: u32 => 32,
    swizzle_a: u32 => 36,
    swizzle_b: u32 => 40,
    swizzle_g: u32 => 44,
    swizzle_r: u32 => 48,
    extended: bool => 52,
    texture_type: u32 => 56,
    image_depth: u32 => 60,
    image_height: u32 => 64,
    image_width: u32 => 68,
    array_stride_64_byte_aligned: u32 => 72,
    r_b_swap: bool => 76,
    texture_base_pointer: u32 => 80,
    reverse: bool => 84,
    transfer_func: u32 => 88,
    flip_texture_y_axis: bool => 92,
    flip_texture_x_axis: bool => 93,
);
record!(SamplerState, SAMPLER_STATE, 64,
    border_color_word_3: u32 => 0,
    border_color_word_2: u32 => 4,
    border_color_word_1: u32 => 8,
    border_color_word_0: u32 => 12,
    maximum_anisotropy: u32 => 16,
    border_color_mode: u32 => 20,
    wrap_i_border: bool => 24,
    wrap_r: u32 => 28,
    wrap_t: u32 => 32,
    wrap_s: u32 => 36,
    fixed_bias: f32 => 40,
    max_level_of_detail: f32 => 44,
    min_level_of_detail: f32 => 48,
    srgb_disable: bool => 52,
    depth_compare_function: u32 => 56,
    anisotropy_enable: bool => 60,
    mip_filter_nearest: bool => 61,
    min_filter_nearest: bool => 62,
    mag_filter_nearest: bool => 63,
);

/// # Safety
/// Retain the source and destination buffers for this client's synchronous
/// texture-formatting job. Pitch is the source stride in 32-bit words.
pub(super) unsafe fn upload(
    connection: u32,
    texture: Texture,
    source: u32,
    destination: u32,
    pitch: u32,
) -> bool {
    if connection == 0
        || source == 0
        || destination == 0
        || texture.width == 0
        || texture.height == 0
    {
        return false;
    }
    let job = texture.transfer(source, destination, pitch);
    let mut elapsed = 0;
    // SAFETY: The live client borrows its TFU request and one timing word.
    unsafe { client::submit(connection, SUBMIT_TFU, &job, &mut elapsed) }
}

/// # Safety
/// A supplied renderer retains its indirect mapping. Both outputs must
/// accept one device address on success.
pub(super) unsafe fn sampler(
    ctx: *mut Renderer,
    texture: Texture,
    source: u32,
    bgra: bool,
    linear: bool,
    clamp: bool,
    addresses: (*mut u32, *mut u32),
) -> bool {
    if ctx.is_null() || source == 0 || texture.width == 0 || texture.height == 0 {
        return false;
    }
    // SAFETY: Only the active renderer owns the indirect stream cursor.
    let ctx = unsafe { &mut *ctx };
    let plan = texture.sampler(ctx.indirect_stream(), linear, clamp);
    // Keep the alignment padding even if the two records did not fit.
    ctx.pass.indirect_bytes = plan.used;
    if !plan.record.valid || ctx.indirect.cpu.is_null() {
        return false;
    }
    // The fixed renderer uses RGBA8, identity swizzles and clamp on R.
    let image = TextureState {
        texture_type: 4,
        texture_base_pointer: source,
        image_width: texture.width,
        image_height: texture.height,
        image_depth: 1,
        extended: true,
        max_level: texture.last_level,
        level_0_is_strictly_uif: true,
        level_0_xor_enable: texture.xor_rows,
        r_b_swap: bgra,
        swizzle_r: 2,
        swizzle_g: 3,
        swizzle_b: 4,
        swizzle_a: 5,
        ..TextureState::default()
    };
    let filter = SamplerState {
        wrap_r: 1,
        wrap_s: plan.wrap.into(),
        wrap_t: plan.wrap.into(),
        mag_filter_nearest: plan.nearest,
        min_filter_nearest: plan.nearest,
        mip_filter_nearest: plan.mip_nearest,
        max_level_of_detail: plan.max_lod,
        anisotropy_enable: plan.anisotropy,
        maximum_anisotropy: 3,
        ..SamplerState::default()
    };
    // SAFETY: A successful reservation spans 64 bytes. Each Mesa packer
    // writes 24 bytes, leaving the last eight bytes of its slot unchanged.
    unsafe {
        let pair = ctx.indirect.cpu.add(plan.record.start as usize);
        image.pack(pair);
        filter.pack(pair.add(32));
        addresses.0.write(plan.record.address);
        addresses.1.write(plan.filter);
    }
    true
}

/// # Safety
/// Supply the retained source and destination required by upload.
// SAFETY: The Metal device invokes the declaration in native/fixed_texture.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_upload_texture(
    connection: u32,
    texture: Texture,
    source: u32,
    destination: u32,
    pitch: u32,
) -> bool {
    // SAFETY: Both buffers belong to this client through completion.
    unsafe { upload(connection, texture, source, destination, pitch) }
}

/// # Safety
/// Retain the renderer, mapping and two output addresses required by sampler.
// SAFETY: The Metal device invokes the declaration in native/fixed_texture.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_sampler(
    ctx: *mut Renderer,
    texture: Texture,
    source: u32,
    bgra: bool,
    linear: bool,
    clamp: bool,
    image: *mut u32,
    filter: *mut u32,
) -> bool {
    // SAFETY: The device lends its renderer and output words until return.
    unsafe { sampler(ctx, texture, source, bgra, linear, clamp, (image, filter)) }
}
