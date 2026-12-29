//! Color conversion commands consumed by the WindowServer shaders. Adapted
//! from graphics/compositor/mfws.h and graphics/metal/device.m at 00a5ce1.

use super::{PROGRAM_OPS, TONE};
use crate::color_ffi::row_offset;
use crate::geometry_ffi::scale_and_add;

const STEP: usize = 7 * 4;
pub(crate) const PARAMS: usize = PROGRAM_OPS as usize * STEP;
const IDENTITY: [f32; 9] = [1., 0., 0., 0., 1., 0., 0., 0., 1.];
const DECODE: [f32; 5] = [2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045];
const ENCODE: [f32; 7] = [1.0 / 2.4, 1.137_119, 0.0, 12.92, 0.0031308, -0.055, 0.0];

#[repr(C)]
pub(crate) struct Tint {
    pub matrix: [f32; 9],
    pub contrast: f32,
    pub inverted: i32,
}

impl Tint {
    pub(crate) fn read(words: &[u64; 10]) -> Self {
        // Matrix entries are signed 32.32. The tone packs unsigned 16.16
        // contrast below the inversion bit in the low word.
        Self {
            matrix: core::array::from_fn(|i| ((words[i] as i64) as f64 / 4294967296.0) as f32),
            contrast: (words[9] & 0x7fff_ffff) as f32 / 65536.0,
            inverted: ((words[9] >> 31) & 1) as i32,
        }
    }
}

fn curve(params: &mut [f32; PARAMS], step: usize, values: &[f32]) {
    let (rows, _) = params[STEP * step..].as_chunks_mut::<4>();
    for (row, value) in rows.iter_mut().zip(values) {
        row[..3].fill(*value);
    }
}

// Contrast and inversion apply to the sRGB signal. The matrix acts on
// linear light, followed by HDR10 or sRGB encoding for the target display.
pub(crate) fn colors(white: f32, tint: Option<&Tint>, params: &mut [f32; PARAMS]) -> u32 {
    let mut program = 0;
    let mut step = 0;
    let matrix = tint.filter(|t| t.matrix != IDENTITY);
    if let Some(tint) = tint.filter(|t| t.contrast > 0.0 || t.inverted != 0) {
        let rest = 1.0 - tint.contrast;
        let scale = 1.0 / rest.max(1.0 / 256.0);
        params[0] = if tint.inverted != 0 { -scale } else { scale };
        params[1] = scale_and_add(params[0], -0.5, 0.5);
        program = TONE;
        step = 1;
        if matrix.is_none() && white <= 0.0 {
            return program;
        }
    }
    curve(params, step, &DECODE);
    program |= 5 << (5 * step);
    step += 1;
    if let Some(tint) = matrix {
        for row in 0..3 {
            for channel in 0..3 {
                params[STEP * step + 4 * channel + row] = tint.matrix[3 * row + channel];
            }
        }
        program |= 1 << (5 * step);
        step += 1;
    }
    if white > 0.0 {
        params[STEP * step] = white / 10000.0;
        program | (16 << (5 * step))
    } else {
        curve(params, step, &ENCODE);
        program | (6 << (5 * step))
    }
}

// Rows transform stored Y', Cb and Cr samples into output channels. Keep
// the original double precision through the multiply-add at each row end.
pub(crate) fn ycc(raw: bool, kr: f64, kb: f64, full: bool) -> [f32; 12] {
    if raw {
        return [0., 0., 1., 0., 1., 0., 0., 0., 0., 1., 0., 0.];
    }
    let kg = 1.0 - kr - kb;
    let (ys, yo, cs, co): (f64, f64, f64, f64) = if full {
        (1.0, 0.0, 1.0, -128.0 / 255.0)
    } else {
        (255.0 / 219.0, -16.0 / 219.0, 255.0 / 224.0, -128.0 / 224.0)
    };
    let rcr = 2.0 * (1.0 - kr);
    let bcb = 2.0 * (1.0 - kb);
    let gcb = -2.0 * kb * (1.0 - kb) / kg;
    let gcr = -2.0 * kr * (1.0 - kr) / kg;
    let mut matrix = [0.0; 12];
    let (rows, _) = matrix.as_chunks_mut::<4>();
    for (row, (a, c)) in rows.iter_mut().zip([(0.0, rcr), (gcb, gcr), (bcb, 0.0)]) {
        row[0] = ys as f32;
        row[1] = (a * cs) as f32;
        row[2] = (c * cs) as f32;
        row[3] = row_offset(yo, a + c, co) as f32;
    }
    matrix
}
