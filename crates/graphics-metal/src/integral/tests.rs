use super::half_pixel;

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
