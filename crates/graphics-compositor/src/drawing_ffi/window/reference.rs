//! Scalar WindowServer picture model from tests/graphics/test_mfws.c.
//! The destination pixel and stage parameters are local to each invocation.
mod blend;
mod fields;
mod stages;

use super::picture::Picture;
use super::sampling::{Sampler, encode_xr10, xr10};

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
/// Each texture must retain its initialized image, including secondary
/// planes or the one-texel summed-area table border, during sampling.
pub(super) unsafe fn draw(pixels: &mut [u32], pitch: usize, format: i32, picture: &Picture<'_>) {
    // SAFETY: The supplied images remain live through this scalar draw.
    let textures = picture
        .textures
        .map(|input| input.map(|texture| unsafe { Sampler::new(texture) }));
    for y in picture.y0..picture.y1 {
        for x in picture.x0..picture.x1 {
            let pixel = &mut pixels[y as usize * pitch + x as usize];
            let dst = unpack(*pixel, format);
            if let Some(source) = picture.source(textures, x, y, dst) {
                *pixel = pack(picture.blend(source, dst), format);
            }
        }
    }
}

pub(super) fn vibrant(matrix: &[f32; 20], params: [f32; 2], pixel: Pixel, weight: f32) -> Pixel {
    blend::vibrant(matrix, params, pixel, weight, false)
}

pub(super) fn distance(u: f32, v: f32, parameters: &[f32; 12]) -> Pixel {
    fields::image(u, v, parameters)
}
