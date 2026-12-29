//! Active, potentially unaligned fields of the bound QuartzCore Uniform.
#![allow(
    unsafe_code,
    reason = "native/uniform.h borrows disjoint uniform fields"
)]

use crate::math_ffi::finite;
use crate::uniform::{Colors, Fields, Glass, Source};
use crate::vertex::half;
use core::mem::offset_of;

const _: () = {
    assert!(size_of::<Fields>() == 8 && align_of::<Fields>() == 1);
    assert!(offset_of!(Fields, active) == 0 && offset_of!(Fields, arguments) == 1);
    assert!(offset_of!(Fields, glass) == 2 && offset_of!(Fields, image) == 3);
    assert!(offset_of!(Fields, blend) == 4 && offset_of!(Fields, texture) == 5);
    assert!(offset_of!(Fields, matrix3) == 6 && offset_of!(Fields, sdf) == 7);
    assert!(size_of::<Glass>() == 16 && align_of::<Glass>() == 4);
    assert!(offset_of!(Glass, width) == 0 && offset_of!(Glass, height) == 4);
    assert!(offset_of!(Glass, radius) == 8 && offset_of!(Glass, present) == 12);
    assert!(offset_of!(Glass, valid) == 13);
    assert!(size_of::<Colors>() == 24 && align_of::<Colors>() == 4);
    assert!(offset_of!(Colors, image) == 0 && offset_of!(Colors, blend) == 8);
    assert!(offset_of!(Colors, sdf) == 16 && offset_of!(Colors, image_valid) == 20);
    assert!(offset_of!(Colors, blend_valid) == 21 && offset_of!(Colors, texture_valid) == 22);
    assert!(offset_of!(Colors, matrix_available) == 23);
};

// SAFETY: Sole native/uniform.h definition. All inputs are scalar shader codes.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_uniform_fields(
    fragment: i32,
    operation: i32,
    first: i32,
    second: i32,
    texture: i32,
    blend: i32,
    tint: i32,
) -> Fields {
    Fields::select(fragment, operation, [first, second], texture, blend, tint)
}

/// # Safety
/// Supply any complete active stage words and the three selected glass
/// floats as specified in native/uniform.h. Lend separate output storage.
// SAFETY: Sole native/uniform.h definition. No data is retained.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_uniform_stages(
    fields: Fields,
    base: *const u8,
    length: usize,
    arguments: &mut [[f32; 12]; 2],
) -> Glass {
    if base.is_null() {
        return Glass::default();
    }
    if fields.arguments {
        // image_arg contains three float4s per stage. A partial final
        // word is ignored and absent coefficients are zero.
        let count = (length / 4).min(24);
        for (index, out) in arguments.iter_mut().flatten().enumerate() {
            let value = if index < count {
                // SAFETY: This active four-byte word is complete and initialized.
                unsafe { base.add(index * 4).cast::<f32>().read_unaligned() }
            } else {
                0.0
            };
            *out = if finite(value) { value } else { 0.0 };
        }
    }
    if !fields.glass || length < 48 {
        return Glass::default();
    }
    // SAFETY: The 48-byte glass record supplies both half extents and
    // the corner radius. Do not borrow the intervening fields.
    unsafe {
        let [width, height] = base.cast::<[f32; 2]>().read_unaligned();
        let radius = base.add(40).cast::<f32>().read_unaligned();
        Glass::decode(width, height, radius)
    }
}

/// # Safety
/// The active source must fit N initialized floats or halves, starting at
/// its byte offset. No scalar alignment is required.
unsafe fn values<const N: usize>(base: *const u8, source: Source) -> [f32; N] {
    match source {
        // SAFETY: The selected N complete words lie in this binding.
        Source::Float(offset) => unsafe { base.add(offset).cast::<[f32; N]>().read_unaligned() },
        Source::Half(offset) => {
            // SAFETY: Same contract for the N complete half words.
            let data = unsafe { base.add(offset).cast::<[u16; N]>().read_unaligned() };
            data.map(|v| half(v, false))
        }
    }
}

/// # Safety
/// Lend the initialized active fields and disjoint, initialized raster
/// arrays in native/uniform.h for this synchronous call.
// SAFETY: Sole native/uniform.h definition. The encoder owns all bindings.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_uniform_colors(
    fields: Fields,
    base: *const u8,
    length: usize,
    inline: bool,
    image: &mut [f32; 20],
    blend: &mut [f32; 20],
    texture: &mut [f32; 12],
    coefficients: &mut [f32; 28],
) -> Colors {
    let layout = fields.layout(if base.is_null() { 0 } else { length }, inline);
    let mut colors = Colors::default();
    if fields.image {
        // SAFETY: 22 halves end at 252. Float values end at 360, inside
        // the 384-byte minimum inline float layout.
        let input = layout.image.map(|source| unsafe { values(base, source) });
        colors.image(input, image);
    }
    if fields.blend {
        // SAFETY: The selected 22 coefficients end at byte 140 or 184.
        let input = layout.blend.map(|source| unsafe { values(base, source) });
        colors.blend(input, blend);
    }
    if fields.texture {
        // SAFETY: The selected 12 coefficients end at byte 232 or 320.
        let input = layout.texture.map(|source| unsafe { values(base, source) });
        colors.texture(input, fields.matrix3, texture);
        match layout.matrix {
            20 => {
                // SAFETY: The checked half layout has at least 248 bytes.
                let data = unsafe { values::<20>(base, Source::Half(208)) };
                colors.coefficients(&data, coefficients);
            }
            28 => {
                // SAFETY: The extended half layout has at least 264 bytes.
                let data = unsafe { values::<28>(base, Source::Half(208)) };
                colors.coefficients(&data, coefficients);
            }
            _ => {}
        }
    }
    if let Some(source) = layout.sdf {
        // SAFETY: One initialized half or float starts at byte 96.
        let [value] = unsafe { values(base, source) };
        colors.smoothing(value);
    }
    colors
}
