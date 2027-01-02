//! Readback of retired half-float and extended-range targets.
use super::super::frame::close;
use super::super::offline::Image;
use super::super::sampling::xr10;
use super::super::v3d::window::decode_half;
use super::super::vectors::Case;
use std::println;

pub(super) const BLACK: u32 = (384 << 20) | (384 << 10) | 384;
pub(super) type Half = [u16; 4];

pub(super) fn floats(
    label: &str,
    image: &Image,
    expected: &[Half],
    bounds: [usize; 4],
    tolerance: [f32; 4],
) -> bool {
    // SAFETY: Called after the frame flush for an initialized RGBA16F target.
    let actual = unsafe { image.pixels::<Half>(expected.len()) };
    let [x0, y0, x1, y1] = bounds;
    let mut first = None;
    let mut wrong = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            let p = y * image.surface.width as usize + x;
            let got = actual[p].map(decode_half);
            let want = expected[p].map(decode_half);
            if (0..4).any(|c| (got[c] - want[c]).abs() > tolerance[c]) {
                first.get_or_insert((got, want));
                wrong += 1;
            }
        }
    }
    let count = (x1 - x0) * (y1 - y0);
    if let Some(([a, b, c, d], [e, f, g, h])) = first {
        println!(
            "  {label:<22} {wrong:5} of {count:5} wrong (first: got {a:.3},{b:.3},{c:.3},{d:.3} want {e:.3},{f:.3},{g:.3},{h:.3})"
        );
    } else {
        println!("  {label:<22} {wrong:5} of {count:5} wrong");
    }
    wrong != 0
}

pub(super) fn extended(case: &Case<'_>, image: &Image, expected: &[u32]) -> bool {
    // SAFETY: These initialized XR images use a 64-word stride. Only format
    // 8 owns a separate 64-byte-stride alpha plane after the first 4096 words.
    let words = unsafe { image.pixels::<u32>(4096) };
    let alpha = if image.surface.fmt == 8 {
        // SAFETY: The extra plane is initialized and the image has retired.
        Some(unsafe { core::slice::from_raw_parts(image.base().add(4096 * 4), 4096) })
    } else {
        None
    };
    let [x0, y0, x1, y1] = case.rect();
    let mut wrong = 0;
    let mut first = None;
    for y in y0..y1 {
        for x in x0..x1 {
            let index = y * 64 + x;
            let word = words[index];
            let want = expected[index];
            let [b, g, r] = [0, 10, 20].map(|shift| xr10(word >> shift) as u8);
            let (reported, bad) = match image.surface.fmt {
                4 => (
                    word,
                    [0, 10, 20]
                        .into_iter()
                        .any(|s| (xr10(word >> s) - xr10(want >> s)).abs() > 2.),
                ),
                8 => {
                    let a = alpha.unwrap()[index];
                    let got = if a == 0 {
                        0
                    } else {
                        u32::from_le_bytes([b, g, r, a])
                    };
                    (got, !close(got, want, 2) || (a == 0 && word != BLACK))
                }
                _ => {
                    let got = if word == 0 || r.max(g).max(b) < 4 {
                        0
                    } else {
                        u32::from_le_bytes([b, g, r, 255])
                    };
                    (word, !close(got, want, 2) || (want == 0 && word != 0))
                }
            };
            if bad || word >> 30 != 0 {
                first.get_or_insert((reported, want));
                wrong += 1;
            }
        }
    }
    let count = (x1 - x0) * (y1 - y0);
    let label = case.label;
    if let Some((got, want)) = first {
        println!(
            "  {label:<22} {wrong:5} of {count:5} wrong (first: got 0x{got:08x} want 0x{want:08x})"
        );
    } else {
        println!("  {label:<22} {wrong:5} of {count:5} wrong");
    }
    wrong != 0
}
