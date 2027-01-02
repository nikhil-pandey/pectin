//! Summed-area tables from tests/graphics/test_integral.c at 93653ac9.
use super::{MaybeUninit, build};
use crate::integral::half_pixel;

// Evaluate binary16 as a signed significand times a power of two.
fn finite_half(bits: u16) -> f32 {
    let exponent = i32::from((bits >> 10) & 31);
    let fraction = f32::from(bits & 1023) / 1024.0;
    let magnitude = match exponent {
        31 => return 0.0,
        0 => fraction * 2.0_f32.powi(-14),
        _ => (1.0 + fraction) * 2.0_f32.powi(exponent - 15),
    };
    if bits & 0x8000 != 0 {
        -magnitude
    } else {
        magnitude
    }
}

#[test]
fn all_half_pixel_encodings() {
    for first in (0..=u16::MAX).step_by(4) {
        let channels = [first, first + 1, first + 2, first + 3];
        let bytes = channels.map(u16::to_ne_bytes);
        let pixel = half_pixel(bytes.as_flattened().try_into().unwrap());
        for (bits, actual) in channels.into_iter().zip(pixel) {
            // Compare the sign of zero as well as the value.
            assert_eq!(actual.to_bits(), finite_half(bits).to_bits(), "{bits:#06x}");
        }
    }
}

#[test]
fn padded_and_truncated_images() {
    const WIDTH: usize = 19;
    const HEIGHT: usize = 23;
    const STRIDE: usize = WIDTH + 1;
    const CELLS: usize = STRIDE * (HEIGHT + 1);

    // The first pixel starts one byte past an aligned address. Every row
    // includes another three bytes of padding.
    #[repr(align(8))]
    struct Source([u8; HEIGHT * (8 * WIDTH + 3) + 1]);
    let data = Source(core::array::from_fn(|i| (i * 197 + i / 3) as u8));
    let pixels = &data.0[1..];
    for half in [true, false] {
        let bytes = if half { 8 } else { 4 };
        let pitch = WIDTH * bytes + 3;
        for length in (0..=HEIGHT * pitch).step_by(7) {
            let mut reference = [[0.0_f32; 4]; CELLS];
            let mut actual = [MaybeUninit::new([f32::from_bits(u32::MAX); 4]); CELLS];
            // Compute each channel on its own. Ignore incomplete pixels,
            // carrying the running sum all the way to the right edge.
            for y in 0..HEIGHT {
                for c in 0..4 {
                    let mut sum = 0.0;
                    for x in 0..WIDTH {
                        let offset = y * pitch + x * bytes;
                        if offset + bytes <= length {
                            let pixel = &pixels[offset..offset + bytes];
                            if half {
                                let bits = u16::from_ne_bytes([pixel[2 * c], pixel[2 * c + 1]]);
                                if bits & 0x7c00 != 0x7c00 {
                                    sum += finite_half(bits);
                                }
                            } else {
                                let channel = if c == 3 { 3 } else { 2 - c };
                                sum += f32::from(pixel[channel]) * (1.0 / 255.0);
                            }
                        }
                        let above = y * STRIDE + x + 1;
                        reference[above + STRIDE][c] = reference[above][c] + sum;
                    }
                }
            }
            // SAFETY: The independent output includes both borders. All
            // source pixels through length lie in the initialized array.
            unsafe {
                build(
                    &mut actual,
                    pixels.as_ptr(),
                    length,
                    pitch,
                    WIDTH,
                    half,
                    false,
                )
            };
            // SAFETY: The entire table started as initialized all-ones
            // words, and build writes only complete initialized pixels.
            let actual = unsafe { actual.assume_init_ref() };
            for (index, (value, expected)) in actual.iter().zip(reference).enumerate() {
                assert_eq!(
                    value.map(f32::to_bits),
                    expected.map(f32::to_bits),
                    "half={half}, length={length}, cell={index}"
                );
            }
        }
    }
}
