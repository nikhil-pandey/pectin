//! Premultiplied RGBA summed-area table for variable blur.
#![forbid(unsafe_code)]

use crate::vertex::half;
use core::mem::MaybeUninit;

#[cfg(test)]
mod tests;

pub(crate) type Pixel = [f32; 4];

pub(crate) fn bytes(width: i32, height: i32) -> usize {
    if width <= 0 || height <= 0 || i64::from(width) * i64::from(height) > 4096 * 2048 {
        return 0;
    }
    (width as usize + 1) * (height as usize + 1) * size_of::<Pixel>()
}

pub(crate) fn half_pixel(bytes: &[u8; 8]) -> Pixel {
    core::array::from_fn(|c| {
        let bits = u16::from_ne_bytes([bytes[2 * c], bytes[2 * c + 1]]);
        // Discard all non-finite encodings before conversion, including
        // signaling NaNs. Preserve the sign of finite zeros.
        if bits & 0x7c00 == 0x7c00 {
            0.0
        } else {
            half(bits, false)
        }
    })
}

fn bgra_pixel(&[b, g, r, a]: &[u8; 4]) -> Pixel {
    [r, g, b, a].map(|v| f32::from(v) * (1.0 / 255.0))
}

pub(crate) fn row(
    source: &[u8],
    is_half: bool,
    above: &[Pixel],
    output: &mut [MaybeUninit<Pixel>],
) {
    if is_half {
        accumulate(
            source.as_chunks::<8>().0.iter().map(half_pixel),
            above,
            output,
        );
    } else {
        accumulate(
            source.as_chunks::<4>().0.iter().map(bgra_pixel),
            above,
            output,
        );
    }
}

fn accumulate(
    mut source: impl Iterator<Item = Pixel>,
    above: &[Pixel],
    output: &mut [MaybeUninit<Pixel>],
) {
    let mut sum = [0.0; 4];
    output[0].write(sum);
    for (index, cell) in output.iter_mut().enumerate().skip(1) {
        if let Some(value) = source.next() {
            for c in 0..4 {
                sum[c] += value[c];
            }
        }
        // Keep the horizontal sum even after a truncated source row.
        cell.write(core::array::from_fn(|c| above[index][c] + sum[c]));
    }
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Coverage {
    pub(crate) low: i32,
    pub(crate) high: i32,
}

pub(crate) fn coverage(last: &[Pixel]) -> Coverage {
    let mut columns = Coverage::default();
    for (x, pair) in last.windows(2).enumerate() {
        if pair[1][3] > pair[0][3] {
            if columns.high == 0 {
                columns.low = x as i32;
            }
            columns.high = (x + 1) as i32;
        }
    }
    columns
}
