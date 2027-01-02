//! CPU pixel operations from graphics/compositor/fragment_blend.h at 0b0f89f6.
#![forbid(unsafe_code)]

use crate::vertex::half;

pub(crate) fn add_channels(source: u32, destination: u32) -> u32 {
    let src = source.to_le_bytes();
    let dst = destination.to_le_bytes();
    u32::from_le_bytes(core::array::from_fn(|i| src[i].saturating_add(dst[i])))
}

// Binary16 round-to-nearest-even as in graphics-v3d/src/job/target.rs.
// A native __fp16 conversion quiets NaNs and retains the high payload bits.
fn narrow(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exponent = ((bits >> 23) & 0xff) as i32 - 112;
    let fraction = bits & 0x7f_ffff;
    if exponent >= 31 {
        return sign
            | if value.is_nan() {
                0x7e00 | (fraction >> 13) as u16
            } else {
                0x7c00
            };
    }
    if exponent < -10 {
        return sign;
    }
    let (mantissa, shift) = if exponent <= 0 {
        (fraction | 0x80_0000, 14 - exponent)
    } else {
        (((exponent as u32) << 23) | fraction, 13)
    };
    let retained = mantissa >> shift;
    let remainder = mantissa & ((1 << shift) - 1);
    let halfway = 1 << (shift - 1);
    let up = remainder > halfway || (remainder == halfway && retained & 1 != 0);
    sign | (retained as u16 + u16::from(up))
}

fn rounded(value: f32) -> f32 {
    half(narrow(value), true)
}

pub(crate) fn transform_rgba(columns: &[f32; 20], source: &[f32; 4]) -> [f32; 4] {
    let mut out = [0.0; 4];
    for (row, value) in out.iter_mut().enumerate() {
        for (column, component) in source.iter().enumerate() {
            let term = rounded(columns[4 * column + row] * component);
            *value = rounded(*value + term);
        }
        *value = rounded(*value + columns[16 + row]);
    }
    out[3] = out[3].clamp(0.0, 1.0);
    out
}

pub(crate) fn add_extended(dst: &mut [u16; 4], source: &[f32; 4], mask: u32) {
    // Masked channels still contribute to the peak. Do not rewrite their bits.
    let mut peak = 1.0;
    for &bits in &dst[..3] {
        let value = half(bits, true);
        if value > peak {
            peak = value;
        }
    }
    const EXTENSION: f32 = 0.1590576171875_f64 as f32;
    let limit = rounded(peak + EXTENSION);
    for (i, channel) in dst.iter_mut().enumerate() {
        if mask & (8 >> i) == 0 {
            continue;
        }
        let sum = rounded(half(*channel, true) + rounded(source[i]));
        *channel = narrow(if i == 3 {
            sum.clamp(0.0, 1.0)
        } else if sum > limit {
            limit
        } else {
            sum
        });
    }
}
