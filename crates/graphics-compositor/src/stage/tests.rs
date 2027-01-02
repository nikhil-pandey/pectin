//! Fragment and raster cases from tests/graphics/stage_parity.c at 3764e180.
use super::{Draw, Stages, factor, mode, normalise};
use crate::geometry::Rect;

// Shorthand operation and input codes from mfws.h. Explicit operations
// consume zero, one or two of the requested inputs.
const SHORTHANDS: [(i32, [i32; 2]); 5] = [
    (0, [0, 0]),
    (1, [0, 0]),
    (1, [2, 0]),
    (2, [0, 2]),
    (4, [0, 0]),
];
const ARITY: [usize; 24] = [
    0, 1, 2, 2, 1, 2, 2, 0, 2, 1, 2, 2, 1, 1, 1, 2, 1, 1, 1, 1, 2, 1, 1, 1,
];
const IMAGE_ARITY: [usize; 9] = [1, 1, 1, 1, 2, 1, 0, 1, 1];
const TEXTURED: [bool; 25] = [
    true, true, true, true, true, false, false, false, false, false, false, false, false, true,
    true, true, true, true, false, true, true, true, true, true, true,
];

fn expected(fs: i32, op: i32, kinds: [i32; 2], texfn: i32) -> Option<Stages> {
    let (op, [first, second]) = if fs == 0 {
        (op, kinds)
    } else {
        *SHORTHANDS.get((fs - 1) as usize)?
    };
    let count = match (op, texfn) {
        (1, f) => *IMAGE_ARITY.get(f as usize)?,
        (_, 0) => *ARITY.get(op as usize)?,
        _ => return None,
    };
    let inputs = match op {
        14 | 19 | 21..=23 => [0, 0],
        15 if matches!(second, 0 | 6) => [0, second],
        20 if matches!(first, 0 | 6) => [first, 0],
        15 | 20 => return None,
        _ => match count {
            0 => [0, 0],
            1 => [first, 0],
            _ => [first, second],
        },
    };
    let used = [
        count >= 1 && *TEXTURED.get(inputs[0] as usize)?,
        count == 2 && *TEXTURED.get(inputs[1] as usize)?,
    ];
    let formats = [if used[0] { 2 } else { 0 }, if used[1] { 15 } else { 0 }];
    Some(Stages {
        op,
        inputs,
        used,
        formats,
        count: if used[1] { 2 } else { i32::from(used[0]) },
    })
}

fn check(actual: Option<Stages>, expected: Option<Stages>) {
    assert_eq!(actual.is_some(), expected.is_some());
    if let (Some(got), Some(want)) = (actual, expected) {
        assert_eq!((got.op, got.count), (want.op, want.count));
        assert_eq!(got.inputs, want.inputs);
        assert_eq!(got.used, want.used);
        assert_eq!(got.formats, want.formats);
    }
}

#[test]
fn stage_inputs_and_legacy_formats() {
    for blend in -1..=9 {
        let inputs = normalise(1, 0, [0; 2], 0, 0, 0).unwrap();
        let result = Stages::resolve(inputs, |_| panic!("color has no texture"), || blend);
        assert_eq!(result.is_some(), (0..=8).contains(&blend));
    }
    let resolve = |inputs| Stages::resolve(inputs, |slot| [(0, 1), (15, 0)][slot], || 0);
    for fs in -1..=6 {
        for op in -1..=24 {
            for texfn in -1..=9 {
                for first in -1..=25 {
                    for second in -1..=25 {
                        let kinds = [first, second];
                        let actual = normalise(fs, op, kinds, texfn, 1, 0).and_then(resolve);
                        check(actual, expected(fs, op, kinds, texfn));
                    }
                }
            }
        }
    }
    // Both explicit inputs have advanced past the end of the preceding loops.
    // Blur replaces these fields regardless of their old contents.
    for taps in 0..=9 {
        for symmetry in -1..=3 {
            let got = normalise(0, 14, [26; 2], 0, taps, symmetry).and_then(resolve);
            let want = if matches!(taps, 1..=8) && matches!(symmetry, 0..=2) {
                Some(Stages {
                    op: 14,
                    inputs: [0, 0],
                    count: 1,
                    used: [true, false],
                    formats: [2, 0],
                })
            } else {
                None
            };
            check(got, want);
        }
    }
}

// Metal factor / operation codes in V3D packet order. The last operation
// values select min and max in the shader, with no native V3D encoding.
const FACTORS: [i32; 11] = [0, 1, 2, 3, 6, 7, 4, 5, 8, 9, 14];
const MODES: [i32; 5] = [0, 1, 2, -1, -1];

fn draw(format: i32, blend: i32) -> Draw {
    Draw {
        format,
        blend,
        state: [0; 6],
        mask: 0,
        target: [640, 480],
        clip: Rect {
            x0: -3,
            y0: 2,
            x1: 400,
            y1: 512,
        },
        vertices: 6,
        strip: false,
    }
}

fn check_raster(draw: &Draw, triangles: u32) {
    let got = draw.raster((512 << 10) / (3 * 40));
    let mut factors = [0; 6];
    if draw.blend == 2 {
        for (index, &value) in draw.state.iter().enumerate() {
            let map: &[i32] = if matches!(index, 2 | 5) {
                &MODES
            } else {
                &FACTORS
            };
            let Some(&code) = map.get(value as usize) else {
                assert_eq!(got.status, 0);
                return;
            };
            factors[index] = code;
        }
    }
    let mask = if draw.mask == 0 {
        15
    } else {
        u32::from(draw.mask % 16)
    };
    if mask == 0 || (draw.format == 4 && mask == 1) || draw.clip.x1 == 0 || triangles == 0 {
        assert_eq!(got.status, 1);
        return;
    }
    if triangles > 4369 {
        assert_eq!(got.status, 0);
        return;
    }
    let xr = matches!(draw.format, 4 | 8 | 9);
    let (shader, hardware, custom) = if xr || (draw.format == 5 && draw.blend != 0) {
        factors = [0; 6];
        (draw.blend + 1, 0, 0)
    } else if draw.blend == 2 && factors.contains(&-1) {
        (3, 0, 0)
    } else {
        // One row per Metal blend, including the SDF union special case.
        [
            (0, 0, 0),
            (0, 1, 0),
            (0, 1, 1),
            (4, 0, 0),
            (5, 0, 0),
            (6, 0, 0),
            (0, 0, 0),
            (8, 0, 0),
            (9, 0, 0),
        ][draw.blend as usize]
    };
    let disabled = if xr {
        0
    } else {
        [15, 7, 11, 3, 13, 5, 9, 1, 14, 6, 10, 2, 12, 4, 8, 0][mask as usize]
    };
    assert_eq!(got.status, 2);
    assert_eq!(
        (got.shader_blend, got.hardware_blend, got.custom),
        (shader, hardware, custom)
    );
    assert_eq!(got.factors, factors);
    assert_eq!((got.mask, got.disabled), (mask, disabled));
    assert_eq!(
        [got.clip.x0, got.clip.y0, got.clip.x1, got.clip.y1],
        [0, 2, draw.clip.x1, 480]
    );
    assert_eq!(got.triangles, triangles);
}

#[test]
fn raster_blends_and_masks() {
    for value in -2..16 {
        assert_eq!(
            factor(value),
            FACTORS.get(value as usize).copied().unwrap_or(-1)
        );
        assert_eq!(
            mode(value),
            MODES.get(value as usize).copied().unwrap_or(-1)
        );
    }
    for format in 0..=16 {
        for blend in 0..=8 {
            let mut d = draw(format, blend);
            for mask in 0..=255 {
                d.mask = mask;
                check_raster(&d, 2);
            }
            d.mask = 0;
            for field in 0..6 {
                for value in 0..=11 {
                    d.state[field] = value;
                    check_raster(&d, 2);
                }
                d.state[field] = 0;
            }
        }
    }
}

#[test]
fn vertex_counts_and_clipping() {
    let cases = [
        (0, 0, 0),
        (1, 0, 0),
        (2, 0, 0),
        (3, 1, 1),
        (4, 1, 2),
        (5, 1, 3),
        (4371, 1457, 4369),
        (4372, 1457, 4370),
        (13107, 4369, 13105),
        (13110, 4370, 13108),
        (u32::MAX, 1431655765, 4294967293),
    ];
    for strip in [false, true] {
        for (vertices, list_count, strip_count) in cases {
            let mut d = draw(1, 0);
            d.vertices = vertices;
            d.strip = strip;
            for x1 in [640, 0] {
                d.clip.x1 = x1;
                check_raster(&d, if strip { strip_count } else { list_count });
            }
        }
    }
}
