// SPDX-License-Identifier: MIT
//! Color, packet and pointer checks from tests/drivers/hdr_test.cpp at 064a5345.
use crate::hdr::{infoframe, nits, pointer, sdr_pointer};
use crate::scanout::{
    ColorFilter, Colors, Light, Matrix, Request, contrast as decode_contrast, cursor_pixel,
};

// Night Shift at 2700 K on macOS 26.
const WARM: [[f64; 3]; 3] = [
    [0.6756, 0.2876, 0.0368],
    [-0.0138, 0.4278, 0.0033],
    [-0.0178, -0.0574, 0.1696],
];
pub(super) const UNTINTED: Light = Light {
    m: [65536, 0, 0, 0, 65536, 0, 0, 0, 65536],
    contrast: 0,
    inverted: false,
    on: false,
};

fn fixed(rows: [[f64; 3]; 3]) -> Matrix {
    Matrix {
        m: core::array::from_fn(|i| (rows[i / 3][i % 3] * 4294967296.0) as i64),
    }
}

fn tint(matrix: Matrix, contrast: u32, inverted: bool) -> Light {
    let mut out = UNTINTED;
    out.set(&Colors {
        matrix,
        contrast,
        inverted,
    });
    out
}

fn pq(nits: f64) -> f64 {
    let y = (nits / 10000.0).powf(0.1593017578125);
    255.0 * ((0.8359375 + 18.8515625 * y) / (1.0 + 18.6875 * y)).powf(78.84375)
}

fn light(code: u32) -> f64 {
    let v = f64::from(code) / 255.0;
    if v > 0.04045 {
        ((v + 0.055) / 1.055).powf(2.4)
    } else {
        v / 12.92
    }
}

fn encode(v: f64) -> f64 {
    255.0
        * if v > 0.0031308 {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        } else {
            12.92 * v
        }
}

fn near(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} differs from {expected} by more than {tolerance}"
    );
}

fn rgb(pixel: u32) -> [f64; 3] {
    [16, 8, 0].map(|shift| f64::from((pixel >> shift) & 255u32))
}

// The native color_buffers workload at 2b661174. Build the wire records
// independently of the structs that the driver reads.
#[test]
fn color_buffers() {
    use crate::scanout_ffi::ColorInput;
    use Request::{Bad, Set, Zero};

    fn write_matrix(bytes: &mut [u8], matrix: Matrix) {
        for (i, word) in matrix.m.into_iter().enumerate() {
            bytes[8 * i..8 * i + 8].copy_from_slice(&word.to_le_bytes());
        }
    }

    let one = Matrix::IDENTITY;
    let mut out = one;
    let mut sent = [0; 144];
    assert!(matches!(
        ColorInput::fixture(Some(&sent), 72).matrix(9, &mut out),
        Zero
    ));
    assert_eq!(out.m, one.m);
    let warm = fixed(WARM);
    write_matrix(&mut sent, warm);
    for bytes in [0, 36, 71, 73, 144] {
        assert!(matches!(
            ColorInput::fixture(Some(&sent), bytes).matrix(9, &mut out),
            Bad
        ));
    }
    assert!(matches!(
        ColorInput::fixture(Some(&sent), 72).matrix(8, &mut out),
        Bad
    ));
    assert!(matches!(
        ColorInput::fixture(None, 72).matrix(9, &mut out),
        Bad
    ));
    assert_eq!(out.m, one.m);
    assert!(matches!(
        ColorInput::fixture(Some(&sent), 72).matrix(9, &mut out),
        Set
    ));
    assert_eq!(out.m, warm.m);
    assert!(out.m[3] < 0);
    const LIMIT: i64 = 16 << 32;
    for far in [i64::MAX, i64::MIN, LIMIT + 1, -LIMIT - 1] {
        let mut bad = [0; 72];
        bad[..8].copy_from_slice(&far.to_le_bytes());
        assert!(matches!(
            ColorInput::fixture(Some(&bad), 72).matrix(9, &mut out),
            Bad
        ));
        assert_eq!(out.m, warm.m);
    }
    write_matrix(&mut sent, one);
    assert!(matches!(
        ColorInput::fixture(Some(&sent), 72).matrix(9, &mut out),
        Set
    ));
    assert_eq!(out.m, one.m);
    assert!(!tint(out, 0, false).on);

    let grayscale = fixed([[0.3, 0.59, 0.11]; 3]);
    let mut wire = [0; 0x88];
    write_matrix(&mut wire[0x20..], grayscale);
    wire[0x80] = 2;
    assert_eq!(&wire[0x20..0x28], &grayscale.m[0].to_le_bytes());
    assert_eq!(wire[0x80], 2);
    assert!(matches!(
        ColorInput::fixture(Some(&wire), 0x88).filter(&mut out),
        Set
    ));
    assert_eq!(out.m, grayscale.m);
    assert!(matches!(
        ColorInput::fixture(None, 0x88).filter(&mut out),
        Bad
    ));
    assert!(matches!(
        ColorInput::fixture(Some(&wire), 0x87).filter(&mut out),
        Bad
    ));
    let mut refused = |change: fn(&mut [u8; 0x88])| {
        let mut bad = wire;
        change(&mut bad);
        assert!(matches!(
            ColorInput::fixture(Some(&bad), 0x88).filter(&mut out),
            Bad
        ));
        assert_eq!(out.m, grayscale.m);
    };
    refused(|f| f[0x80] = 9);
    refused(|f| f[0x84] = 1);
    refused(|f| f[0x18] = 1);
    refused(|f| f[0x68] = 1);
    refused(|f| f[0x40..0x48].copy_from_slice(&(LIMIT + 1).to_le_bytes()));
    let mut off = [0; 0x88];
    off[0] = 1;
    off[0x80] = 2;
    assert!(matches!(
        ColorInput::fixture(Some(&off), 0x88).filter(&mut out),
        Set
    ));
    assert_eq!(out.m, one.m);

    let mut level = 7;
    for bad in [-0.5, 1.0001, f32::INFINITY, f32::NAN, -f32::NAN] {
        assert!(!ColorInput::fixture(Some(&bad.to_le_bytes()), 4).contrast(&mut level));
        assert_eq!(level, 7);
    }
    let mut half = [0; 8];
    half[..4].copy_from_slice(&0.5f32.to_le_bytes());
    assert!(!ColorInput::fixture(Some(&half), 3).contrast(&mut level));
    assert!(!ColorInput::fixture(Some(&half), 8).contrast(&mut level));
    assert!(!ColorInput::fixture(None, 4).contrast(&mut level));
}

#[test]
fn tint_request() {
    let zero = Matrix { m: [0; 9] };
    assert!(matches!(zero.request(9), Request::Zero));
    let night = fixed(WARM);
    assert!(matches!(night.request(8), Request::Bad));
    assert!(matches!(night.request(9), Request::Set));
    assert!(night.m[3] < 0);
    for value in [
        i64::MAX,
        i64::MIN,
        Matrix::LARGEST + 1,
        -Matrix::LARGEST - 1,
    ] {
        let mut bad = zero;
        bad.m[0] = value;
        assert!(matches!(bad.request(9), Request::Bad));
    }
    assert!(matches!(Matrix::IDENTITY.request(9), Request::Set));
    assert!(!tint(Matrix::IDENTITY, 0, false).on);
}

#[test]
fn color_filter() {
    let after = |matrix: Matrix, first: Matrix| {
        let mut out = Matrix { m: [0; 9] };
        matrix.after(&first, &mut out);
        out
    };
    let gray = [0.3, 0.59, 0.11];
    let grayscale = fixed([gray; 3]);
    let night = fixed(WARM);
    let one = Matrix::IDENTITY;
    let filter = || ColorFilter {
        none: 0,
        unused: [0; 7],
        before: [0; 3],
        matrix: grayscale,
        behind: [0; 3],
        location: 2,
        option: 0,
    };
    let mut sent = filter();
    assert!(matches!(sent.request(), Request::Set));
    assert_eq!(sent.matrix.m, grayscale.m);
    let refused = |change: fn(&mut ColorFilter)| {
        let mut bad = filter();
        change(&mut bad);
        assert!(matches!(bad.request(), Request::Bad));
    };
    refused(|f| f.location = 9);
    refused(|f| f.option = 1);
    refused(|f| f.before[2] = 1);
    refused(|f| f.behind[0] = 1);
    refused(|f| f.matrix.m[4] = Matrix::LARGEST + 1);
    let mut off = ColorFilter {
        none: 1,
        matrix: Matrix { m: [0; 9] },
        ..filter()
    };
    assert!(matches!(off.request(), Request::Set));
    assert_eq!(off.matrix.m, one.m);
    assert_eq!(after(one, one).m, one.m);
    assert_eq!(after(night, one).m, night.m);
    assert_eq!(after(one, grayscale).m, grayscale.m);

    // The filter comes first, so every color becomes a shade of the same warm white.
    let both = after(night, grayscale);
    for (i, value) in both.m.into_iter().enumerate() {
        let [r, g, b] = WARM[i / 3];
        near(value as f64 / 4294967296.0, (r + g + b) * gray[i % 3], 1e-8);
    }
    let far = Matrix {
        m: [-Matrix::LARGEST; 9],
    };
    assert_eq!(after(far, far).m, [768 * Matrix::ONE; 9]);
    assert_eq!(tint(after(far, far), 0, false).m[0], 768 * 65536);
}

#[test]
fn tinted_pointer() {
    let warm = tint(fixed(WARM), 0, false);
    let mut white = [65535; 3];
    warm.apply(&mut white);
    let expected = [1.0, 0.4173, 0.0944];
    for (value, want) in white.into_iter().zip(expected) {
        near(f64::from(value) / 65535.0, want, 0.0002);
    }

    let identity = tint(Matrix::IDENTITY, 0, false);
    for r in (0..256).step_by(15) {
        for g in (0..256).step_by(15) {
            for b in (0..256).step_by(15) {
                let pixel = 0x8000_0000 | r << 16 | g << 8 | b;
                assert_eq!(sdr_pointer(pixel, &UNTINTED), pixel);
                assert_eq!(
                    pointer(pixel, 200, &identity),
                    pointer(pixel, 200, &UNTINTED)
                );
                let out = sdr_pointer(pixel, &warm);
                assert_eq!(out >> 24, 0x80);
                let [red, green, blue] = [r, g, b].map(light);
                for (code, [x, y, z]) in rgb(out).into_iter().zip(WARM) {
                    let want = (x * red + y * green + z * blue).clamp(0.0, 1.0);
                    near(code, encode(want), 0.8);
                }
            }
        }
    }
    let out = pointer(0xffff_ffff, 200, &warm);
    for (code, want) in rgb(out).into_iter().zip(expected) {
        near(code, pq(want * 200.0), 1.5);
    }
}

// The contrast table produced by IOMobileFramebuffer on macOS 27.2.1.
fn contrast_table(level: f64, at: u32) -> f64 {
    let low = (256.0 * level / 2.0) as u32;
    let high = (256.0 * (1.0 - level / 2.0)) as u32;
    if at < low {
        0.0
    } else if at < high {
        (f64::from(at - low) * 256.0 / f64::from(high - low)).floor() / 256.0
    } else {
        1.0
    }
}

#[test]
fn contrast() {
    for bad in [-0.5, 1.0001, f32::INFINITY, f32::NAN, -f32::NAN] {
        assert_eq!(decode_contrast(bad.to_bits()), None);
    }
    for i in 0..=1000 {
        let value = i as f32 / 1000.0;
        assert_eq!(
            decode_contrast(value.to_bits()),
            Some((value * 65536.0) as u32)
        );
    }
    for value in [-0.0f32, 1e-30, 1e-42] {
        assert_eq!(decode_contrast(value.to_bits()), Some(0));
    }
    assert_eq!(decode_contrast(1.0f32.to_bits()), Some(65536));
    for step in 0..=20 {
        let c = f64::from(step) / 20.0;
        let level = (c * 65536.0) as u32;
        let plain = tint(Matrix::IDENTITY, level, false);
        let inverse = tint(Matrix::IDENTITY, level, true);
        assert_eq!(plain.on, step != 0);
        assert!(inverse.on);
        for code in 0..256 {
            let want = 0.5 + (f64::from(code) / 255.0 - 0.5) / (1.0 - c).max(1.0 / 256.0);
            let actual = f64::from(plain.tone(code));
            near(actual, 255.0 * want.clamp(0.0, 1.0), 0.51);
            assert_eq!(inverse.tone(code), plain.tone(255 - code));
            if c <= 0.9 {
                near(
                    actual / 255.0,
                    contrast_table(c, code),
                    2.0 / 256.0 / (1.0 - c),
                );
            }
        }
    }
    let invert = tint(Matrix::IDENTITY, 0, true);
    assert_eq!(sdr_pointer(0x80ff_0040, &invert), 0x8000_ffbf);
    assert_eq!(
        pointer(0xff00_0000, 200, &invert),
        pointer(0xffff_ffff, 200, &UNTINTED)
    );
    assert_eq!(
        sdr_pointer(0xff00_0000, &tint(fixed(WARM), 0, true)),
        sdr_pointer(0xffff_ffff, &tint(fixed(WARM), 0, false))
    );
    let contrast = tint(Matrix::IDENTITY, 20000, false);
    for code in 0..256 {
        assert_eq!(
            sdr_pointer(0xff00_0000 | code, &contrast) & 255,
            contrast.tone(code)
        );
    }
}

#[test]
fn hdr_pointer() {
    for white in [80, 200, 417, 1000] {
        for code in 0..256 {
            let out = pointer(0xff00_0000 | (code * 0x10101), white, &UNTINTED);
            assert_eq!(out >> 24, 255);
            for channel in rgb(out) {
                near(channel, pq(light(code) * f64::from(white)), 1.5);
            }
        }
        assert_eq!(pointer(0x00ff_ffff, white, &UNTINTED) >> 24, 0);
        let shadow = pq(light(255 - 77) * f64::from(white)) / pq(f64::from(white));
        let alpha = pointer(77 << 24, white, &UNTINTED) >> 24;
        near(1.0 - f64::from(alpha) / 255.0, shadow, 0.012);
    }
    let red = pointer(0xffff_0000, 200, &UNTINTED);
    for (code, fraction) in rgb(red).into_iter().zip([0.6274, 0.0691, 0.0164]) {
        near(code, pq(fraction * 200.0), 1.5);
    }
}

#[test]
fn hdr_infoframe() {
    for code in 0..=255 {
        let expected = 50.0 * 2.0f64.powf(f64::from(code) / 32.0);
        near(f64::from(nits(code)), expected, 1.0 + expected / 300.0);
    }

    // Unpack alternating three- and four-byte register writes.
    let mut image = [0; 9];
    infoframe(0x62, &mut image);
    let mut bytes = [0u8; 36];
    for (i, word) in image.into_iter().enumerate() {
        let start = i / 2 * 7 + (i % 2) * 3;
        let count = 3 + i % 2;
        bytes[start..start + count].copy_from_slice(&word.to_le_bytes()[..count]);
    }
    assert_eq!(bytes.into_iter().fold(0, u8::wrapping_add), 0);
    assert_eq!(&bytes[..3], &[0x87, 1, 26]);
    assert_eq!(&bytes[4..6], &[2, 0]);
    assert_eq!(
        u32::from(bytes[22]) + 256 * u32::from(bytes[23]),
        nits(0x62)
    );
}

#[test]
fn cursor_upload() {
    use crate::scanout::{CursorShape, Rect};
    use crate::scanout_ffi::upload_to_array;

    let pixel = 0xffff_ffff;
    assert_eq!(cursor_pixel(pixel, 0, &UNTINTED), pixel);
    let shown = cursor_pixel(pixel, 200, &UNTINTED);
    assert_eq!(shown, pointer(pixel, 200, &UNTINTED));
    assert_ne!(shown, pixel);
    let mut half = Matrix::IDENTITY;
    half.m[8] /= 2;
    assert_eq!(cursor_pixel(pixel, 0, &tint(half, 0, false)), 0xffff_ffbc);
    let cursor = CursorShape {
        width: 1,
        height: 1,
        rect: Rect {
            width: 1,
            height: 1,
            ..Rect::default()
        },
    };
    let mut shadow = [0; 128 * 128];
    shadow[0] = pixel;
    let mut bank = [0; 128 * 128];
    upload_to_array(&cursor, &shadow, &mut bank, 0, &UNTINTED);
    assert_eq!(bank[0], 0xffff_ffff);
    upload_to_array(&cursor, &shadow, &mut bank, 200, &UNTINTED);
    // The 200-nit white falls in the PQ table interval centered at 196 nits.
    assert_eq!(bank[0], 0xff93_9393);
    upload_to_array(&cursor, &shadow, &mut bank, 0, &tint(half, 0, false));
    assert_eq!(bank[0], 0xffff_ffbc);
}
