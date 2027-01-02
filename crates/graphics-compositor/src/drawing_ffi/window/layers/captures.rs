//! Four render targets for the glass, capture and blur sequences.
use super::super::entry_ffi;
use super::super::frame::{compare_region, texel};
use super::super::offline::{Gpu, Image};
use super::super::reference::unpack;
use super::super::sampling::Sampler;
use super::super::v3d::window::{decode_half, half};
use super::super::vectors::{Counts, Input, grid};
use super::{
    compare::{Half, floats},
    float::bgra,
};
use crate::drawing_ffi::{ClientDraw, Source};
use crate::stage;
use std::{vec, vec::Vec};

type Pixel = [f32; 4];

fn get(x: i32, y: i32, rgba: bool) -> Pixel {
    if !(0..64).contains(&x) || !(0..64).contains(&y) {
        return [0.; 4];
    }
    if rgba {
        [x * 4, y * 4, 128, 255 - x * 2].map(|v| v as f32 / 255.)
    } else {
        unpack(texel(x as usize, y as usize), 0)
    }
}

fn bilinear(x: f32, y: f32, rgba: bool) -> Pixel {
    let (x, y) = (x - 0.5, y - 0.5);
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - ix as f32, y - iy as f32);
    let [a, b, c, d] =
        [(ix, iy), (ix + 1, iy), (ix, iy + 1), (ix + 1, iy + 1)].map(|(u, v)| get(u, v, rgba));
    core::array::from_fn(|k| {
        (a[k] * (1. - fx) + b[k] * fx) * (1. - fy) + (c[k] * (1. - fx) + d[k] * fx) * fy
    })
}

fn draw(
    gpu: &Gpu,
    dst: &Image,
    mut job: ClientDraw,
    bounds: [i32; 4],
    uv: [f32; 4],
    second: [f32; 4],
) -> i32 {
    let [x0, y0, x1, y1] = bounds;
    let vertices = [(0, 0), (1, 0), (0, 1), (1, 0), (1, 1), (0, 1)].map(|(i, j)| {
        [
            [x0, x1][i] as f32,
            [y0, y1][j] as f32,
            uv[i * 2],
            uv[1 + j * 2],
            second[i * 2],
            second[1 + j * 2],
            1.,
            1.,
            1.,
            1.,
        ]
    });
    job.dst = dst.surface.clone();
    job.write_mask = 15;
    job.clip_x0 = x0;
    job.clip_y0 = y0;
    job.clip_x1 = x1;
    job.clip_y1 = y1;
    gpu.queue_strip(job, &vertices)
}

const FACE: [f32; 12] = [
    0.55, 0.05, 0., 0.42, 0.02, 0.52, 0.04, 0.45, 0., 0.03, 0.56, 0.48,
];

fn glass_color(texture: &Sampler<'_>, u: f32, v: f32) -> [f32; 3] {
    let delta = 1.5 / 64.;
    let [center, a, b, c, d] = [
        (0., 0.),
        (-delta, -delta),
        (delta, -delta),
        (-delta, delta),
        (delta, delta),
    ]
    .map(|(x, y)| texture.sample(u + x, v + y));
    let [mut r, mut g, mut b, alpha] =
        core::array::from_fn(|i| 0.4 * center[i] + 0.15 * (a[i] + b[i] + c[i] + d[i]));
    if alpha > 1e-4 && alpha < 0.999 {
        r /= alpha;
        g /= alpha;
        b /= alpha;
    }
    let luma = 0.212646 * r + 0.715332 * g + 0.0722046 * b;
    let sv = (1. - luma * 0.65).clamp(0., 1.);
    let kv = 1. + 0.300049 * (1. - sv);
    let sl = sv * luma;
    let [cr, cg, cb] = [r, g, b].map(|value| sl + (sv * value - sl) * kv);
    core::array::from_fn(|i| {
        let row = &FACE[i * 4..];
        let mapped = row[0] * cr + row[1] * cg + row[2] * cb + row[3];
        let color = [r, g, b][i];
        color + (mapped - color) * 0.85
    })
}

fn glass(
    gpu: &Gpu,
    counts: &mut Counts,
    target: &Image,
    texture: &Input,
    linear: &Input,
    sdf: &Input,
) -> Vec<u32> {
    let clear = [0.15, 0.25, 0.35, 1.];
    counts.queued += i32::from(gpu.clear(&target.surface, clear));
    let unit = [0., 0., 1., 1.];
    for backdrop in [true, false] {
        let src = if backdrop {
            linear.source.clone()
        } else {
            Source::default()
        };
        let rect = if backdrop {
            [0, 0, 64, 64]
        } else {
            [64, 0, 128, 32]
        };
        let job = ClientDraw {
            op: stage::GLASS_TEX,
            inputs: [if backdrop { stage::TEX } else { stage::WHITE }, stage::TEX],
            textures: [src, sdf.source.clone()],
            blend: 1,
            glass_cm: FACE,
            glass_cm_ok: 1,
            glass_op: if backdrop { 0.85 } else { 0.70 },
            glass_mlc: if backdrop { 0.65 } else { 0. },
            ..ClientDraw::default()
        };
        counts.queued += draw(
            gpu,
            target,
            job,
            rect,
            if backdrop { unit } else { [0.; 4] },
            unit,
        );
    }
    // The 2x capture flips Y and offsets the destination by (4, 2).
    let capture = |x: f32, y: f32| [-124. + 2. * (x + 4.), 120. - 2. * (y + 2.)];
    let [u0, v0] = capture(63.5, 31.5);
    let [u1, v1] = capture(127.5, 63.5);
    counts.queued += draw(
        gpu,
        target,
        ClientDraw {
            op: stage::COPY_CLAMP,
            textures: [texture.source.clone(), Source::default()],
            copy_rc: [2., 2., 60., 60.],
            copy_edge: 4,
            ..ClientDraw::default()
        },
        [64, 32, 128, 64],
        [u0, v0, u1, v1],
        [0.; 4],
    );
    // SAFETY: Both reference textures are initialized, separate from GPU
    // output and retained by the layer workload until all comparisons finish.
    let (sdf, texture) = unsafe { (Sampler::new(&sdf.texture), Sampler::new(&linear.texture)) };
    let background = bgra(clear);
    let dst = unpack(background, 0);
    grid(128, 64, |x, y| {
        if x >= 64 && y >= 32 {
            let [sx, sy] = capture(x as f32, y as f32);
            return bgra(bilinear(sx.clamp(2., 60.), sy.clamp(2., 60.), false));
        }
        let backdrop = x < 64;
        let aa = if backdrop { 1. } else { 2. };
        let (u, v) = (((x % 64) as f32 + 0.5) / 64., (y as f32 + 0.5) * aa / 64.);
        let sample = sdf.sample(u, v);
        let coverage = (0.5 - sample[0] / aa).clamp(0., 1.) * sample[3].clamp(0., 1.);
        if coverage <= 0. {
            return background;
        }
        let rim = (1. - (sample[0] / aa + 1.).abs()).clamp(0., 1.);
        let (color, light, alpha) = if backdrop {
            (glass_color(&texture, u, v), 0.22 * rim, coverage)
        } else {
            ([FACE[3], FACE[7], FACE[11]], 0.25 * rim, coverage * 0.70)
        };
        let [r, g, b] = color.map(|c| (c + (1. - c) * light).clamp(0., 1.) * alpha);
        let src = [r, g, b, alpha];
        bgra(core::array::from_fn(|i| src[i] + dst[i] * (1. - alpha)))
    })
}

fn downsample(gpu: &Gpu, counts: &mut Counts, target: &Image, texture: &Source) -> Vec<u32> {
    let offsets = [-1.5, -0.5, 1.5, -0.5, -1.5, 0.5, 1.5, 0.5];
    let weights = [0.20, 0.30, 0.30, 0.20];
    for (mode, x, start) in [(1, 0, -2.), (2, 64, 0.)] {
        let mut job = ClientDraw {
            op: stage::CS_CAP_DS,
            textures: [texture.clone(), Source::default()],
            copy_edge: mode,
            ..ClientDraw::default()
        };
        job.blur_off[..8].copy_from_slice(&offsets);
        if mode == 1 {
            job.blur_w[..4].copy_from_slice(&weights);
        }
        counts.queued += draw(
            gpu,
            target,
            job,
            [x, 0, x + 64, 64],
            [start, start, start + 64., start + 64.],
            [0.; 4],
        );
    }
    grid(128, 64, |x, y| {
        let mut out = [0.; 4];
        let mut taps = |sx: f32, sy: f32, u: f32, v: f32, weights: [f32; 4]| {
            for (k, weight) in weights.into_iter().enumerate() {
                let t = bilinear(u + sx * offsets[k * 2], v + sy * offsets[k * 2 + 1], false);
                for c in 0..4 {
                    out[c] += weight * t[c];
                }
            }
        };
        if x < 64 {
            taps(1., 1., x as f32 - 1.5, y as f32 - 1.5, weights);
        } else {
            for sy in [1., -1.] {
                for sx in [1., -1.] {
                    taps(sx, sy, (x - 64) as f32 + 0.5, y as f32 + 0.5, [0.0625; 4]);
                }
            }
        }
        bgra(out)
    })
}

fn hdr(
    gpu: &Gpu,
    counts: &mut Counts,
    target: &mut Image,
    texture: &Source,
    rgba: &Source,
) -> Vec<Half> {
    target.surface.fmt = 5;
    let base = [1.25, 0.50, 0.25, 1.].map(half);
    target.initialize(&vec![base; 128 * 64]);
    let unit = [0., 0., 64., 64.];
    counts.queued += draw(
        gpu,
        target,
        ClientDraw {
            op: stage::COPY_CLAMP,
            textures: [rgba.clone(), Source::default()],
            blend: 1,
            copy_rc: [4., 4., 58., 58.],
            copy_edge: 4,
            ..ClientDraw::default()
        },
        [0, 0, 64, 64],
        unit,
        [0.; 4],
    );

    let offsets = [0.5, 1.5, 3.];
    let weights = [0.25, 0.15, 0.10];
    let mut job = ClientDraw {
        op: stage::CS_BLUR,
        textures: [texture.clone(), Source::default()],
        blend: 1,
        blur_taps: 3,
        blur_div_a: 1,
        blur_edr: 1.15,
        copy_rc: [72., 8., 120., 56.],
        copy_edge: 1,
        ..ClientDraw::default()
    };
    for (index, offset) in offsets.into_iter().enumerate() {
        job.blur_off[index * 2] = offset;
    }
    job.blur_w[..3].copy_from_slice(&weights);
    counts.queued += draw(
        gpu,
        target,
        job,
        [64, 0, 128, 64],
        unit,
        [64., 0., 128., 64.],
    );

    grid(128, 64, |x, y| {
        let (u, v) = ((x % 64) as f32 + 0.5, y as f32 + 0.5);
        let src = if x < 64 {
            bilinear(u.clamp(4., 58.), v.clamp(4., 58.), true)
        } else if (72..120).contains(&x) && (8..56).contains(&y) {
            let mut color = [0.; 4];
            for (offset, weight) in offsets.into_iter().zip(weights) {
                let left = bilinear(u - offset, v, false);
                let right = bilinear(u + offset, v, false);
                for c in 0..4 {
                    color[c] += weight * (left[c] + right[c]);
                }
            }
            let inv = 1. / color[3].max(0.001);
            for value in &mut color {
                *value *= inv;
            }
            for value in &mut color[..3] {
                *value *= 1.15;
            }
            color
        } else {
            bilinear(u, v, false)
        };
        let remaining = 1. - src[3].clamp(0., 1.);
        core::array::from_fn(|i| half(src[i] + decode_half(base[i]) * remaining))
    })
}

fn quadrants(gpu: &Gpu, counts: &mut Counts, target: &Image, texture: &Source) -> Vec<u32> {
    let mut expected = vec![0; 128 * 64];
    for (x0, y0, mode, n, scale) in [
        (0, 0, 0, 1, 1.),
        (64, 0, 103, 3, 2.),
        (0, 32, 104, 4, 2.),
        (64, 32, 108, 8, 2.),
    ] {
        let bounds = [x0, y0, x0 + 64, y0 + 32];
        let range = if mode == 0 { [4, 4, 60, 28] } else { bounds };
        counts.queued += draw(
            gpu,
            target,
            ClientDraw {
                op: stage::CS_BLUR,
                textures: [texture.clone(), Source::default()],
                blur_taps: mode,
                blur_edr: 1.,
                copy_rc: range.map(|v| v as f32),
                ..ClientDraw::default()
            },
            bounds,
            [0., 0., 64. * scale, 32. * scale],
            bounds.map(|v| v as f32),
        );
        for y in range[1]..range[3] {
            for x in range[0]..range[2] {
                let u = ((x - x0) as f32 + 0.5) * scale;
                let v = ((y - y0) as f32 + 0.5) * scale;
                let color = if mode == 0 {
                    bilinear(u, v, false)
                } else {
                    let ix = (u - 0.5 * n as f32 + 0.5).floor() as i32;
                    let iy = (v - 0.5 * n as f32 + 0.5).floor() as i32;
                    let mut sum = [0.; 4];
                    for j in 0..n {
                        for i in 0..n {
                            let value = get(ix + i, iy + j, false);
                            for c in 0..4 {
                                sum[c] += value[c];
                            }
                        }
                    }
                    let inv = 1. / (n * n) as f32;
                    sum.map(|c| c * inv)
                };
                expected[(y * 128 + x) as usize] = bgra(color);
            }
        }
    }
    expected
}

pub(super) struct Captures {
    images: [Image; 4],
    glass: Vec<u32>,
    samples: Vec<u32>,
    hdr: Vec<Half>,
    blur: Vec<u32>,
}

impl Captures {
    pub(super) fn render(
        gpu: &Gpu,
        counts: &mut Counts,
        texture: &Input,
        linear: &Input,
        rgba: &Input,
        sdf: &Input,
    ) -> Result<Self, i32> {
        let mut images = [
            gpu.layer(c"p6_glass_xhu", 128, 64, 4)?,
            gpu.layer(c"p6_cap_ds", 128, 64, 4)?,
            gpu.layer(c"p6_f16_sover", 128, 64, 8)?,
            gpu.layer(c"p6_cs_ds", 128, 64, 4)?,
        ];
        let glass = glass(gpu, counts, &images[0], texture, linear, sdf);
        entry_ffi::end_encoding();
        let samples = downsample(gpu, counts, &images[1], &texture.source);
        entry_ffi::end_encoding();
        let hdr = hdr(gpu, counts, &mut images[2], &texture.source, &rgba.source);
        entry_ffi::end_encoding();
        // Leave the last slot open until the next target transition.
        let blur = quadrants(gpu, counts, &images[3], &texture.source);
        counts.expected += 12;
        Ok(Self {
            images,
            glass,
            samples,
            hdr,
            blur,
        })
    }

    pub(super) fn compare(&self) -> bool {
        let region = |index: usize, label, expected: &[u32], bounds| {
            // SAFETY: Readback follows the final flush of all 128x64 targets.
            let pixels = unsafe { self.images[index].pixels::<u32>(128 * 64) };
            compare_region(label, pixels, expected, 128, bounds, 2)
        };
        let mut failed = region(0, "w6 glass_tex+bg", &self.glass, [0, 0, 64, 64]);
        failed |= region(0, "w6 glass_tex not0", &self.glass, [64, 0, 128, 32]);
        failed |= region(0, "w6 cap_xhu 2x flip", &self.glass, [64, 32, 128, 64]);
        failed |= region(1, "w6 cap_ds 4-tap", &self.samples, [0, 0, 64, 64]);
        failed |= region(1, "w6 cap_ds 16-tap", &self.samples, [64, 0, 128, 64]);
        failed |= floats(
            "w6 cap_bsov f16",
            &self.images[2],
            &self.hdr,
            [0, 0, 64, 64],
            [0.02; 4],
        );
        failed |= floats(
            "w6 cs_narrow3+sover",
            &self.images[2],
            &self.hdr,
            [64, 0, 128, 64],
            [0.02; 4],
        );
        failed |= region(3, "w6 cs_blur copy", &self.blur, [0, 0, 64, 32]);
        failed |= region(3, "w6 cs_ds3", &self.blur, [64, 0, 128, 32]);
        failed |= region(3, "w6 cs_ds4", &self.blur, [0, 32, 64, 64]);
        failed |= region(3, "w6 cs_ds8", &self.blur, [64, 32, 128, 64]);
        failed
    }
}
