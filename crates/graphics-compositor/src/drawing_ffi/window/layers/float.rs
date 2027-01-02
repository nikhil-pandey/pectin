//! CPU expectations for bounded and unbounded blends and the distance union.
use super::super::offline::{Gpu, Image};
use super::super::picture::Picture;
use super::super::reference::{distance, unpack, vibrant};
use super::super::v3d::window::{decode_half, half};
use super::super::vectors::{Case, Counts, grid};
use super::compare::Half;
use crate::stage;
use std::{vec, vec::Vec};

pub(super) fn bgra([r, g, b, a]: [f32; 4]) -> u32 {
    u32::from_le_bytes([b, g, r, a].map(|v| (v.clamp(0., 1.) * 255. + 0.5) as u8))
}

pub(super) fn render(
    gpu: &Gpu,
    counts: &mut Counts,
    image: &mut Image,
    cases: &[Case<'_>],
) -> Vec<Half> {
    let mut pixels = grid(64, 64, |x, y| {
        [x as f32 / 63. * 0.5, y as f32 / 63. * 0.5, 0.25, 1.].map(half)
    });
    image.surface.fmt = 5;
    image.initialize(&pixels);
    for case in cases {
        counts.draw(case, gpu, &image.surface, true);
        // These four cases run the byte reference on a clamped copy, then
        // convert only pixels inside the draw back to half precision.
        let mut tmp: Vec<_> = pixels
            .iter()
            .map(|pixel| bgra(pixel.map(decode_half)))
            .collect();
        case.model(&mut tmp, 64, 0);
        let [x0, y0, x1, y1] = case.rect();
        for y in y0..y1 {
            for x in x0..x1 {
                let p = y * 64 + x;
                pixels[p] = unpack(tmp[p], 0).map(half);
            }
        }
    }
    let matrix = [
        1.1, 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.2, 0., 0., 0., 0., 1., 0.6, -0.9, 0.3, 0.,
    ];
    let case = Case::new(
        "unbounded Bvcm",
        [16, 16, 48, 48],
        Picture {
            op: stage::COLOR,
            color: [1., 1., 1., 0.75],
            blend: 4,
            bvcm_ok: 1,
            bvcm: matrix,
            unbounded: 1,
            ..Picture::default()
        },
        [None, None],
    );
    counts.draw(&case, gpu, &image.surface, false);
    for y in 16..48 {
        for x in 16..48 {
            let pixel = &mut pixels[y * 64 + x];
            let dst = pixel.map(decode_half);
            let src = vibrant(&matrix, [0.; 2], dst, 0.75);
            *pixel = core::array::from_fn(|c| {
                let value = src[c] + dst[c] * (1. - src[3]);
                half(if c == 3 { value.clamp(0., 1.) } else { value })
            });
        }
    }
    pixels
}

pub(super) fn union(gpu: &Gpu, counts: &mut Counts, image: &mut Image) -> Vec<Half> {
    image.surface.fmt = 5;
    image.initialize(&vec![[0u16; 4]; 4096]);
    let rectangle = |uv, st, blend, sdf_k| {
        Case::new(
            "sdf_out",
            [0, 0, 64, 64],
            Picture {
                uv: [uv, [0.; 4]],
                color: [1.; 4],
                op: stage::SDF_OUT,
                inputs: [stage::RSD, 0],
                blend,
                sdf_k,
                st: [st, [0.; 12]],
                ..Picture::default()
            },
            [None, None],
        )
    };
    let first = rectangle(
        [-32., -32., 32., 32.],
        [20., 18., 0., 0.25, 1., 0., 0., 1., 0., 0., 0., 0.],
        0,
        0.,
    );
    let second = rectangle(
        [-22., -26., 42., 38.],
        [12., 10., 0., 0., 1., 0., 0., 1., 0., 0., 0., 0.],
        6,
        6.,
    );
    counts.draw(&first, gpu, &image.surface, false);
    counts.draw(&second, gpu, &image.surface, false);
    grid(64, 64, |x, y| {
        let (u, v) = (x as f32 + 0.5, y as f32 + 0.5);
        let d = distance(-32. + u, -32. + v, &first.picture.st[0])
            .map(half)
            .map(decode_half);
        let s = distance(-22. + u, -26. + v, &second.picture.st[0]);
        let k = (0.5 - 0.5 * (s[1] * d[1] + s[2] * d[2])).clamp(0., 1.) * second.picture.sdf_k;
        let h = if k > 0. {
            ((d[0] - s[0]) * 0.5 / k + 0.5).clamp(0., 1.)
        } else if s[0] < d[0] {
            1.
        } else {
            0.
        };
        let mix = |j: usize| d[j] + (s[j] - d[j]) * h;
        [mix(0) - k * h * (1. - h), mix(1), mix(2), 1.].map(half)
    })
}
