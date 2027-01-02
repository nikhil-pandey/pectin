// Port of tests/graphics/test_blit.c at 8b9bac3b.
use super::{Bitmap, Clip, Coverage, Layer, composite, fill, over, rgb_row};
use crate::bitmap::Sample;

const NO_MASK: Coverage = Coverage {
    base: core::ptr::null(),
    pitch: 0,
    length: 0,
};

fn bitmap(bytes: &mut [u8], pitch: usize, width: usize, height: usize) -> Bitmap {
    Bitmap {
        base: bytes.as_mut_ptr(),
        pitch,
        length: bytes.len(),
        width,
        height,
        format: 80,
    }
}

fn layer(x: usize, y: usize, width: usize, height: usize) -> Layer {
    Layer {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn opacity() {
    for a in 0..=255 {
        for fg in 0..=255 {
            for bg in 0..=255 {
                let background = bg * (255 - a) / 256;
                let value = if a == 0 {
                    bg
                } else {
                    (fg + background).min(255)
                };
                let alpha = if a == 0 { bg } else { a + background };
                let src = (a << 24) | (fg * 0x0001_0101);
                let expected = (alpha << 24) | (value * 0x0001_0101);
                assert_eq!(
                    over(src, bg * 0x0101_0101),
                    expected,
                    "a={a}, fg={fg}, bg={bg}"
                );
            }
        }
    }
}

#[test]
fn edges() {
    let mut bytes = [33; 64];
    let mut source = [255; 32];
    let mut blit = |out: &mut [u8], length, area| {
        let dst = bitmap(&mut out[1..40], 13, 3, 5);
        let src = bitmap(&mut source[1..][..length], 4, 1, 1);
        let clip = Clip {
            left: 1,
            top: 1,
            right: 3,
            bottom: 5,
        };
        // SAFETY: Both live, initialized slices cover their declared lengths.
        unsafe { composite(dst, src, NO_MASK, area, clip, false) };
    };
    blit(&mut bytes, 4, layer(0, 0, 3, 3));
    assert_eq!((bytes[0], bytes[17], bytes[18]), (33, 33, 255));
    assert_eq!((bytes[39], bytes[40]), (33, 33));
    // Truncating each weight before summation can lose two units at the
    // bottom right corner even when all four samples are equal.
    let edge = Sample::new(2 * (65536 / 3) + 65536 / 6, 1);
    assert_eq!((edge.first, edge.second, edge.fraction), (0, 0, 85));
    assert_eq!(bytes[35], 253);
    bytes.fill(11);
    blit(&mut bytes, 3, layer(1, 1, 1, 1));
    assert_eq!(bytes, [11; 64]);
    blit(&mut bytes, 4, layer(1, 1, 1, 1));
    for (i, byte) in bytes.into_iter().enumerate() {
        assert_eq!(byte, if (18..=21).contains(&i) { 255 } else { 11 });
    }
    let alpha = Coverage {
        base: source.as_ptr(),
        pitch: 4,
        length: 7,
    };
    assert_eq!(alpha.row(1, 3), Some(4));
    assert_eq!(alpha.row(1, 4), None);
    assert_eq!(alpha.row(usize::MAX, 3), None);
}

#[test]
fn fill_and_sample() {
    let mut pixels = [0; 48];
    let dst = bitmap(&mut pixels[..24], 16, 4, 3);
    let read = |pixels: &[u8], row: usize, x: usize| {
        let offset = 16 * row + 4 * x;
        u32::from_ne_bytes(pixels[offset..][..4].try_into().unwrap())
    };
    // SAFETY: The first 24 bytes of the initialized buffer are writable.
    unsafe { fill(dst, layer(1, 0, 1, 3), 0xff12_3456, false) };
    assert_eq!(read(&pixels, 0, 1), 0xff12_3456);
    assert_eq!(read(&pixels, 1, 1), 0xff12_3456);
    assert_eq!(read(&pixels, 2, 1), 0);
    // SAFETY: The same mapping includes all initialized blend backgrounds.
    unsafe { fill(dst, layer(2, 0, usize::MAX, usize::MAX), 0x8040_4040, true) };
    assert_eq!(read(&pixels, 0, 3), 0x8040_4040);
    assert_eq!(read(&pixels, 1, 2), 0);
    let mut rgb = [0; 12];
    // SAFETY: The first row is complete and rgb holds four triples.
    unsafe { rgb_row(rgb.as_mut_ptr(), dst, NO_MASK, 4, 3, 0) };
    assert_eq!(&rgb[3..6], &[0x12, 0x34, 0x56]);

    let dst = bitmap(&mut pixels, 16, 4, 3);
    // SAFETY: All three rows are now writable.
    unsafe { fill(dst, layer(0, 0, 4, 3), 0xffff_ffff, false) };
    // SAFETY: All samples are initialized and rgb holds at least three triples.
    unsafe { rgb_row(rgb.as_mut_ptr(), dst, NO_MASK, 3, 2, 1) };
    let mut scaled = [0; 24];
    let image = bitmap(&mut scaled, 12, 3, 2);
    let clip = Clip {
        left: 0,
        top: 0,
        right: 3,
        bottom: 2,
    };
    // SAFETY: Both images have complete, initialized rows and scaled is writable.
    unsafe { composite(image, dst, NO_MASK, layer(0, 0, 3, 2), clip, false) };
    for x in 0..3 {
        assert_eq!(rgb[3 * x], scaled[12 + 4 * x + 2]);
    }
}
