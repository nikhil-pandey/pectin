//! Scalar WindowServer picture model from tests/graphics/test_mfws.c.
//! The destination pixel and stage parameters are local to each invocation.
mod blend;
mod fields;
mod stages;

use super::picture::{Picture, Texture};
use super::sampling::{Sampler, encode_xr10, xr10};
use core::mem::MaybeUninit;

type Pixel = [f32; 4];

#[derive(Clone, Copy)]
struct Uv {
    u: f32,
    v: f32,
    du: f32,
    dv: f32,
}

fn sat(v: f32) -> f32 {
    v.clamp(0., 1.)
}

pub(super) fn unpack(word: u32, format: i32) -> Pixel {
    if format == 2 {
        return [
            xr10(word >> 20) / 255.,
            xr10(word >> 10) / 255.,
            xr10(word) / 255.,
            1.,
        ];
    }
    let mut rgba = word.to_le_bytes().map(|v| f32::from(v) / 255.);
    if format != 1 {
        rgba.swap(0, 2);
    }
    rgba
}

pub(super) fn pack(mut pixel: Pixel, format: i32) -> u32 {
    if format == 2 {
        return (encode_xr10(pixel[0]) << 20)
            | (encode_xr10(pixel[1]) << 10)
            | encode_xr10(pixel[2]);
    }
    if format != 1 {
        pixel.swap(0, 2);
    }
    u32::from_le_bytes(pixel.map(|c| (sat(c) * 255.).round_ties_even() as u8))
}

/// # Safety
/// Supply a writable initialized pixel rectangle at the given pitch.
/// All non-null textures must remain readable with the layout required
/// by their selected operations, including summed-area table borders.
pub(super) unsafe fn draw(pixels: *mut u32, pitch: i32, format: i32, picture: &Picture) {
    // SAFETY: Each active slot points at the descriptor and planes retained
    // by the caller. No reads of image data occur until the selected stage.
    let textures = picture
        .textures
        .map(|ptr| unsafe { ptr.as_ref().map(|t| Sampler::new(t)) });
    for y in picture.y0..picture.y1 {
        for x in picture.x0..picture.x1 {
            // SAFETY: Only the caller's active rectangle is read or written.
            let pixel = unsafe { pixels.add((y * pitch + x) as usize) };
            // SAFETY: Pixel storage is initialized before the first picture.
            let dst = unpack(unsafe { pixel.read() }, format);
            if let Some(source) = picture.source(textures, x, y, dst) {
                let result = pack(picture.blend(source, dst), format);
                // SAFETY: This pixel belongs to the exclusive output rectangle.
                unsafe { pixel.write(result) };
            }
        }
    }
}

// SAFETY: These are the test-only entries for the remaining C vectors.
// Each call completes before the fixture reuses its image or parameters.
#[unsafe(no_mangle)]
unsafe extern "C" fn ref_draw(pixels: *mut u32, pitch: i32, format: i32, picture: &Picture) {
    // SAFETY: The native cases pass initialized images covering their rectangles.
    unsafe { draw(pixels, pitch, format, picture) };
}

// SAFETY: The native cases lend one initialized descriptor and four writable floats.
#[unsafe(no_mangle)]
unsafe extern "C" fn ref_sample(
    texture: &Texture,
    u: f32,
    v: f32,
    result: &mut MaybeUninit<Pixel>,
) {
    // SAFETY: All selected texture rows and planes remain live through this read.
    result.write(unsafe { Sampler::new(texture) }.sample(u, v));
}

// SAFETY: Both rectangle vectors pass their twelve-word stage array and a distinct output.
#[unsafe(no_mangle)]
unsafe extern "C" fn ref_sdf_image(
    u: f32,
    v: f32,
    params: &[f32; 12],
    result: &mut MaybeUninit<Pixel>,
) {
    result.write(fields::image(u, v, params));
}

// SAFETY: The remaining unbounded case lends its fixed-size coefficients and
// pixel, with independent writable storage for all four channels.
#[unsafe(no_mangle)]
unsafe extern "C" fn ref_vcm(
    matrix: &[f32; 20],
    params: &[f32; 2],
    pixel: &Pixel,
    weight: f32,
    result: &mut MaybeUninit<Pixel>,
    clamp: i32,
) {
    result.write(blend::vibrant(matrix, *params, *pixel, weight, clamp != 0));
}

// SAFETY: The fixture uses the native scalar XR conversion signatures.
#[unsafe(no_mangle)]
extern "C" fn xr10_u8(word: u32) -> f32 {
    xr10(word)
}

// SAFETY: The fixture passes one floating point component by value.
#[unsafe(no_mangle)]
extern "C" fn u8_to_xr10(value: f32) -> u32 {
    encode_xr10(value)
}

// SAFETY: The fixture passes a single channel by value.
#[unsafe(no_mangle)]
extern "C" fn ref_satf(value: f32) -> f32 {
    sat(value)
}
