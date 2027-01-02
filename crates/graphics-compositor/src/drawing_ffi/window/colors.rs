//! Independent sRGB, HDR10 and display program comparisons for the desktop.
use super::offline::Gpu;
use super::v3d;
use crate::color::display::{self, PARAMS, Tint};
use crate::pipeline::TONE;
use std::{print, println};

fn light(v: f64) -> f64 {
    if v > 0.04045 {
        ((v + 0.055) / 1.055).powf(2.4)
    } else {
        v / 12.92
    }
}

fn code(v: f64) -> f64 {
    if v > 0.0031308 {
        1.055 * v.powf(1. / 2.4) - 0.055
    } else {
        12.92 * v
    }
}

fn pq(value: f64) -> f64 {
    let y = value.powf(0.1593017578125);
    ((0.8359375 + 18.8515625 * y) / (1. + 18.6875 * y)).powf(78.84375)
}

fn hdr10(v: f64, white: f32) -> f64 {
    1023. * pq(light(v.max(0.)) * f64::from(white) / 10000.)
}

fn run_colors(mut program: u32, params: &[f32; PARAMS], mut rgb: [f64; 3]) -> [f64; 3] {
    for step in params.as_chunks::<28>().0 {
        if program == 0 {
            break;
        }
        rgb = core::array::from_fn(|i| {
            let p = |row: usize| f64::from(step[4 * row + i]);
            let m = rgb[i].abs();
            match program & 31 {
                1 => p(0) * rgb[0] + p(1) * rgb[1] + p(2) * rgb[2] + p(3),
                TONE => (f64::from(step[0]) * rgb[i] + f64::from(step[1])).clamp(0., 1.),
                5 => (if m > p(4) {
                    (p(1) * m + p(2)).powf(p(0))
                } else {
                    p(3) * m
                })
                .copysign(rgb[i]),
                6 => (if m < p(4) {
                    p(3) * m + p(6)
                } else {
                    (p(1) * m + p(2)).powf(p(0)) + p(5)
                })
                .copysign(rgb[i]),
                16 => pq(rgb[i].max(0.) * f64::from(step[0])),
                _ => 0.,
            }
        });
        program >>= 5;
    }
    rgb.map(|v| v.clamp(0., 1.))
}

impl Gpu {
    pub(super) fn hdr10_display(&self) -> bool {
        let (Some(f16), Some(bgra), Some(mut dst)) = (
            self.desktop(c"hdr desktop", 8),
            self.desktop(c"sdr desktop", 4),
            self.desktop(c"hdr10", 4),
        ) else {
            return false;
        };
        // Input extends below black and up to about four times the light of white.
        let mut half = [[0u16; 4]; 4096];
        let mut bytes = [0u32; 4096];
        for i in 0..4096 {
            let (x, y) = (i as u32 % 64, i as u32 / 64);
            half[i] = [
                1.8 * x as f32 / 63.,
                1.8 * y as f32 / 63.,
                1.1 * ((x ^ y) & 31) as f32 / 31. - 0.1,
                (x & 3) as f32 / 3.,
            ]
            .map(v3d::window::half);
            bytes[i] = (x * 4) << 16 | (y * 4) << 8 | ((x ^ y) * 4) | ((x & 1) << 31);
        }
        if !self.write(&f16, &half)
            || !self.write(&bgra, &bytes)
            || !self.write(&dst, &[0x55555555u32; 4096])
        {
            return false;
        }
        dst.surface.fmt = 11;
        let mut kept = [0; 4096];
        let mut passed = true;
        for pass in 0..3 {
            let white = if pass == 2 { 417. } else { 203. };
            let area = if pass == 0 {
                [0, 0, 64, 64]
            } else {
                [13, 21, 50, 47]
            };
            let mut source = if pass == 1 {
                bgra.surface.clone()
            } else {
                f16.surface.clone()
            };
            if pass != 1 {
                source.fmt = 6;
            }
            let mut params = [0.; PARAMS];
            source.program = display::colors(white, None, &mut params);
            source.parameters = params.as_ptr();
            if pass == 0 && !self.clear(&dst.surface, [0., 0., 0., 1.]) {
                return false;
            }
            if !self.color_copy(&dst, source, area) {
                return false;
            }
            if self.connection.is_none() {
                continue;
            }
            let got = self.output::<u32>(&dst);
            let [x0, y0, x1, y1] = area;
            let mut worst = 0f64;
            for (i, &pixel) in got.iter().enumerate() {
                let (x, y) = (i % 64, i / 64);
                if !(x0..x1).contains(&x) || !(y0..y1).contains(&y) {
                    passed &= pixel == kept[i];
                    continue;
                }
                for (c, &component) in half[i][..3].iter().enumerate() {
                    let value = if pass == 1 {
                        f64::from((bytes[i] >> (16 - 8 * c)) & 255) / 255.
                    } else {
                        f64::from(v3d::window::decode_half(component))
                    };
                    let channel = f64::from((pixel >> (20 - 10 * c)) & 1023);
                    worst = worst.max((channel - hdr10(value, white)).abs());
                }
                passed &= pixel >> 30 == 3;
            }
            println!("hdr10 pass {pass}: at most {worst:.2} of 1023 off");
            passed &= worst <= 2.;
            kept.copy_from_slice(got);
        }
        self.release([f16, bgra, dst]);
        if passed {
            println!("PASS desktop picture for an HDR display");
        }
        passed
    }

    pub(super) fn tint(&self) -> bool {
        const SAME: [f32; 9] = [1., 0., 0., 0., 1., 0., 0., 0., 1.];
        const WARM: [f32; 9] = [
            0.6756, 0.2876, 0.0368, -0.0138, 0.4278, 0.0033, -0.0178, -0.0574, 0.1696,
        ];
        let cases = [
            ("matrix", WARM, 0., 0, 3),
            ("inverted", SAME, 0., 1, 1),
            ("contrast 0.4", SAME, 0.4, 0, 1),
            ("contrast 1", SAME, 1., 0, 1),
            ("all", WARM, 0.25, 1, 4),
        ];
        let (Some(src), Some(mut dst)) = (self.desktop(c"desktop", 4), self.desktop(c"tinted", 4))
        else {
            return false;
        };
        let pixels: [u32; 4096] = core::array::from_fn(|i| {
            let i = i as u32;
            0xff000000
                | (((i & 15) * 17) << 16)
                | ((((i >> 4) & 15) * 17) << 8)
                | (((i >> 8) & 15) * 17)
        });
        if !self.write(&src, &pixels) {
            return false;
        }
        let mut passed = true;
        for (name, matrix, contrast, inverted, stages) in cases {
            let tint = Tint {
                matrix,
                contrast,
                inverted,
            };
            for hdr in [false, true] {
                let white = if hdr { 203. } else { 0. };
                let top = if hdr { 1023 } else { 255 };
                let mut params = [0.; PARAMS];
                let program = display::colors(white, Some(&tint), &mut params);
                let mut source = src.surface.clone();
                source.program = program;
                source.parameters = params.as_ptr();
                dst.surface.fmt = if hdr { 11 } else { 0 };
                let expected = if hdr && stages == 1 { 3 } else { stages };
                passed &= (32 - program.leading_zeros()).div_ceil(5) == expected;
                if !self.color_copy(&dst, source, [0, 0, 64, 64]) {
                    return false;
                }
                let output = self.connection.map(|_| self.output::<u32>(&dst));
                let (mut worst, mut shader) = (0f64, 0f64);
                for (i, &pixel) in pixels.iter().enumerate() {
                    let input = [16, 8, 0].map(|shift| f64::from((pixel >> shift) & 255) / 255.);
                    let linear = input.map(|value| {
                        let v = if inverted != 0 { 1. - value } else { value };
                        light(
                            (0.5 + (v - 0.5) / f64::from(1.0f32 - contrast).max(1. / 256.))
                                .clamp(0., 1.),
                        )
                    });
                    let run = run_colors(program, &params, input);
                    for (c, row) in matrix.as_chunks::<3>().0.iter().enumerate() {
                        let value = f64::from(row[0]) * linear[0]
                            + f64::from(row[1]) * linear[1]
                            + f64::from(row[2]) * linear[2];
                        let s = code(value.clamp(0., 1.));
                        let want = if hdr { hdr10(s, white) } else { 255. * s };
                        worst = worst.max((run[c] * f64::from(top) - want).abs());
                        if let Some(out) = output {
                            let shift = if hdr { 20 - 10 * c } else { 16 - 8 * c };
                            shader = shader.max((f64::from((out[i] >> shift) & top) - want).abs());
                        }
                    }
                }
                let mode = if hdr { "HDR10" } else { "SDR" };
                print!("tint {name} {mode}: program at most {worst:.3} of {top} off");
                if output.is_some() {
                    print!(", pixels {shader:.2}");
                }
                println!();
                passed &= worst <= 0.1 && shader <= if hdr { 2. } else { 1. };
            }
        }
        let mut params = [0.; PARAMS];
        let tint = Tint {
            matrix: WARM,
            contrast: 0.,
            inverted: 0,
        };
        let program = display::colors(0., Some(&tint), &mut params);
        let full = run_colors(program, &params, [1.; 3]);
        for (got, want) in full.into_iter().zip([1., 0.678, 0.340]) {
            passed &= (got - want).abs() <= 0.002;
        }
        self.release([src, dst]);
        println!(
            "{} tinted desktop picture",
            if passed { "PASS" } else { "FAIL" }
        );
        passed
    }
}
