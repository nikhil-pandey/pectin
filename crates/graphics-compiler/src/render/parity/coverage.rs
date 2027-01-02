//! rp_cover_draw at 20fd91c with packed test inputs.
use super::super::{Position, Transform, coverage};

fn reference(
    m: [f32; 16],
    width: u32,
    height: u32,
    strip: bool,
    vertices: &[[f32; 4]],
) -> Option<Vec<[i32; 4]>> {
    if m[3] != 0. || m[7] != 0. || m[11] != 0. || m[15] != 1. || m[8] != 0. || m[9] != 0. {
        return None;
    }
    for value in m {
        if !(-8.0..=8.0).contains(&value) {
            return None;
        }
    }
    let mut rects = Vec::new();
    let mut low = [0.; 2];
    let mut high = [0.; 2];
    for (i, v) in vertices.iter().enumerate() {
        if v[3] != 1.
            || !(-65536.0..=65536.0).contains(&v[0])
            || !(-65536.0..=65536.0).contains(&v[1])
            || !(-8192.0..=8192.0).contains(&v[2])
        {
            return None;
        }
        for j in 0..2 {
            let a = f64::from(m[j]) * f64::from(v[0]);
            let b = f64::from(m[j + 4]) * f64::from(v[1]);
            if !(-8.0..=8.0).contains(&a) || !(-8.0..=8.0).contains(&b) {
                return None;
            }
            let clip = a + b + f64::from(m[j + 12]);
            if !(-2.0..=2.0).contains(&clip) {
                return None;
            }
            let pos = if j != 0 {
                (1. - clip) * 0.5 * f64::from(height)
            } else {
                (1. + clip) * 0.5 * f64::from(width)
            };
            if i == 0 || (!strip && i % 3 == 0) {
                low[j] = pos;
                high[j] = pos;
            } else {
                if pos < low[j] {
                    low[j] = pos;
                }
                if pos > high[j] {
                    high[j] = pos;
                }
            }
        }
        if if strip {
            i + 1 == vertices.len()
        } else {
            i % 3 == 2
        } {
            rects.push([
                (low[0] - 2.) as i32,
                (low[1] - 2.) as i32,
                (high[0] + 3.) as i32,
                (high[1] + 3.) as i32,
            ]);
        }
    }
    Some(rects)
}

pub(super) fn window_server() {
    let values = [
        f32::NEG_INFINITY,
        -65536.,
        -8192.,
        -8.,
        -2.,
        -1.,
        -0.,
        0.125,
        1.,
        2.,
        8.,
        8192.,
        65536.,
        f32::INFINITY,
        f32::NAN,
    ];
    let mut vertices = core::array::from_fn::<_, 192, _>(|i| {
        [
            (i % 17) as f32 / 8. - 1.,
            (i % 33) as f32 / 16. - 1.,
            0.,
            1.,
        ]
    });
    for n in 3..=192 {
        for strip in [false, true] {
            for k in 0..=20 {
                let mut matrix = [
                    1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
                ];
                let saved = vertices[n - 1];
                let value = values[n % values.len()];
                if k < 16 {
                    matrix[k] = value;
                } else if k < 20 {
                    vertices[n - 1][k - 16] = value;
                }
                let (width, height) = if n % 2 != 0 {
                    (8192, 877)
                } else {
                    (1729, 8192)
                };
                let expected = reference(matrix, width, height, strip, &vertices[..n]);
                let got = coverage(Transform(matrix), width, height, n as u32, strip, |i| {
                    Position(vertices[i as usize])
                });
                assert_eq!(
                    got.as_ref().is_some_and(|g| g.count != 0),
                    expected.is_some()
                );
                let actual = got.as_ref().map(|g| &g.rects[..g.count as usize]);
                assert_eq!(actual, expected.as_deref());
                vertices[n - 1] = saved;
            }
        }
    }
}
