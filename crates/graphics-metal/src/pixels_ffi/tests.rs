// Port of tests/graphics/test_pixels.c at 8b9bac3b.
use super::{Format, Pixel};
use crate::pixels::{bilerp, byte_half, byte_xr, half_byte, xr_byte};
use crate::vertex::half;

#[test]
fn half_components() {
    for bits in 0..=u16::MAX {
        let expected = match bits {
            0x8000.. => 0,
            0x3c00.. => 255,
            _ => (half(bits, false) * 255.0 + 0.5) as u32,
        };
        assert_eq!(half_byte(bits), expected, "{bits:#06x}");
    }
    for byte in 0..=u8::MAX {
        let value = u32::from(byte);
        let h = byte_half(byte);
        assert_eq!(half_byte(h), value);
        let f = f32::from(byte) * (1.0 / 255.0);
        let expected = if byte == 0 {
            0
        } else {
            (f.to_bits() >> 13) - (112 << 10)
        };
        assert_eq!(u32::from(h), expected);
        assert_eq!(xr_byte(byte_xr(value)), value);
    }
}

fn write(row: &mut [u8], x: usize, format: usize, color: u32) {
    let pixel = Pixel::new(format);
    let offset = pixel.row_offset(x);
    let texel = &mut row[offset..][..pixel.bytes];
    // SAFETY: The slice bounds one writable texel, with no alignment requirement.
    unsafe { pixel.store(texel.as_mut_ptr(), color) };
}

fn read(row: &[u8], x: usize, format: usize, alpha: Option<&[u8]>) -> u32 {
    let pixel = Pixel::new(format);
    let offset = pixel.row_offset(x);
    let texel = &row[offset..][..pixel.bytes];
    // SAFETY: The initialized input slice includes the whole unaligned texel.
    unsafe { pixel.load(texel.as_ptr(), alpha.map(|plane| plane[x])) }
}

#[test]
fn rows() {
    #[repr(align(8))]
    struct Storage([u8; 36]);
    let mut bytes = Storage([0; 36]);
    let row = &mut bytes.0[1..]; // deliberately unaligned
    let color = 0xae12_ff58;
    for format in [70, 71, 80, 81, 110, 115, 552, 553] {
        write(row, 2, format, color);
        assert_eq!(read(row, 2, format, None), color);
    }
    // Native Metal clears of red with two-thirds alpha.
    for (format, expected) in [(90, 0x8000_03ff), (94, 0xbff0_0000)] {
        write(row, 1, format, 0xaaff_0000);
        assert_eq!(u32::from_ne_bytes(row[4..8].try_into().unwrap()), expected);
        assert_eq!(read(row, 1, format, None), 0xaaff_0000);
    }
    write(row, 1, 1, color);
    assert_eq!(read(row, 1, 1, None), 0xaeae_aeae);
    write(row, 1, 30, color);
    assert_eq!(read(row, 1, 30, None), 0xae12_1212);
    let alpha = [0, 174];
    write(row, 0, 550, color);
    write(row, 1, 550, color);
    assert_eq!(read(row, 0, 550, Some(&alpha)), 0);
    assert_eq!(read(row, 1, 550, Some(&alpha)), color);
    assert_eq!(read(row, 1, 550, None), 0xff12_ff58);
    write(row, 0, 551, 0xff03_0303);
    assert_eq!(read(row, 0, 551, None), 0);
    assert_eq!(read(row, 0, 554, None), 0xff03_0303);
    assert!(Format::new(553).readable);
    assert!(!Format::new(562).readable);
    assert_eq!(Format::new(501).bytes, 2);
    assert_eq!(Format::new(500).bytes, 1);
    assert_eq!(Format::new(123).bytes, 16);
    assert_eq!((bytes.0[0], bytes.0[35]), (0, 0));
}

#[test]
fn filtering() {
    let colors = [0x1020_3040, 0x4455_6677, 0x80e8_ecfa, 0xffff_ffff];
    for y in 0..=256 {
        for x in 0..=256 {
            let weights = [
                (256 - x) * (256 - y) / 256,
                x * (256 - y) / 256,
                (256 - x) * y / 256,
                x * y / 256,
            ];
            let mut expected = 0;
            for shift in [0, 8, 16, 24] {
                let mut sum = 128;
                for (color, weight) in colors.into_iter().zip(weights) {
                    sum += ((color >> shift) & 255) * weight;
                }
                expected |= (sum / 256) << shift;
            }
            assert_eq!(bilerp(colors, x, y), expected, "x={x}, y={y}");
        }
    }
}
