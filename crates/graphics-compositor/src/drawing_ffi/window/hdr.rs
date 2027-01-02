//! Color programs, unbounded half-float windows and ten-bit desktop inputs.
use super::offline::{Gpu, Image};
use super::{blur, entry_ffi, v3d};
use crate::color::display::PARAMS;
use crate::drawing_ffi::{ClientDraw, Source, submit};
use crate::stage::COPY_CLAMP;
use core::ffi::CStr;
use core::ptr::{from_ref, null_mut};
use std::println;

const SIDE: usize = 64;
const PIXELS: usize = SIDE * SIDE;

// These LP64 pixel representations have no padding or invalid bit patterns.
pub(super) trait Pixel: Copy {}
impl Pixel for u32 {}
impl Pixel for [u16; 4] {}

fn matrix(params: &mut [f32; PARAMS], stage: usize, values: [[f32; 3]; 3]) {
    for (c, row) in values.into_iter().enumerate() {
        for (i, value) in row.into_iter().enumerate() {
            params[stage * 28 + 4 * i + c] = value;
        }
    }
}

fn product(row: [f32; 3], rgb: [f32; 3]) -> f32 {
    row[0] * rgb[0] + row[1] * rgb[1] + row[2] * rgb[2]
}

fn ramp(x: usize, width: usize) -> [f32; 4] {
    let t = (x as f32 + 0.5) / width as f32;
    let from = [0.95, 0.85, 0.8, 1.];
    let to = [0.5, 0.45, 0.4, 0.25];
    core::array::from_fn(|i| from[i] + (to[i] - from[i]) * t)
}

impl Gpu {
    pub(super) fn desktop(&self, name: &CStr, bpp: u32) -> Option<Image> {
        self.image(name, 64, 64, 64 * bpp, bpp, 4096 * bpp)
    }

    pub(super) fn write<T: Pixel>(&self, image: &Image, pixels: &[T]) -> bool {
        assert!(size_of_val(pixels) <= image.surface.len as usize);
        // SAFETY: These fresh BOs are exclusively CPU-owned until submission.
        // The byte count fits the allocation and input lives in separate memory.
        unsafe {
            let map = v3d::window::mapping(image.buffer).cast::<T>();
            map.copy_from_nonoverlapping(pixels.as_ptr(), pixels.len());
            self.connection.is_none() || v3d::window::sync(self.device, image.buffer)
        }
    }

    pub(super) fn output<'a, T: Pixel>(&self, image: &'a Image) -> &'a [T] {
        assert!(self.connection.is_some());
        assert_eq!(image.surface.len as usize, PIXELS * size_of::<T>());
        // SAFETY: The hardware comparisons borrow the entire mapped output
        // after flushing and finish reading it before the next submission.
        unsafe { core::slice::from_raw_parts(v3d::window::mapping(image.buffer).cast(), PIXELS) }
    }

    pub(super) fn release<const N: usize>(&self, images: [Image; N]) {
        for image in images {
            // SAFETY: Each allocation is consumed once, after its final flush.
            unsafe { v3d::destroy_buffer(self.device, image.buffer) };
        }
    }

    fn render(&self, mut draw: ClientDraw, area: [usize; 4], normalized: bool) -> bool {
        let [x0, y0, x1, y1] = area.map(|v| v as f32);
        let vertices = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| {
            let (u, v) = if normalized {
                (x / 64., y / 64.)
            } else {
                (x, y)
            };
            // The gradient uses a stage-zero picture. Direct strips use both UVs.
            let (s, t) = if normalized { (0., 0.) } else { (u, v) };
            [x, y, u, v, s, t, 1., 1., 1., 1.]
        });
        draw.clip_x1 = 64;
        draw.clip_y1 = 64;
        draw.verts = vertices.as_ptr().cast();
        draw.count = 4;
        draw.strip = 1;
        // SAFETY: The stack strip and program parameters survive staging.
        // The comparison retains all participating images through the flush.
        if unsafe {
            submit(
                entry_ffi::draw_ops(),
                self.connection.unwrap_or(0),
                from_ref(&draw).cast(),
                null_mut(),
            )
        } == 0
        {
            return false;
        }
        entry_ffi::flush_shared();
        true
    }

    pub(super) fn color_copy(&self, dst: &Image, source: Source, area: [usize; 4]) -> bool {
        self.render(
            ClientDraw {
                dst: dst.surface.clone(),
                op: COPY_CLAMP,
                textures: [source, Source::default()],
                write_mask: 15,
                copy_edge: 1,
                copy_rc: [0., 0., 63., 63.],
                ..ClientDraw::default()
            },
            area,
            false,
        )
    }

    pub(super) fn gradient(&self) -> i32 {
        let (Some(mut src), Some(dst)) = (
            self.image(c"gradient ramp", 256, 1, 2048, 8, 4096),
            self.desktop(c"gradient", 4),
        ) else {
            return 2;
        };
        let rows = [[4., -3.25, 0.25], [-1.25, 2.5, -0.25], [0., -0.75, 1.75]];
        let mut params = [0.; PARAMS];
        params[..3].fill(3.);
        matrix(&mut params, 1, rows);
        for (k, value) in [1. / 2.4, 1.137_119, 0., 12.92, 0.0031308, -0.055, 0.]
            .into_iter()
            .enumerate()
        {
            params[56 + k * 4..59 + k * 4].fill(value);
        }
        let texels: [[u16; 4]; 256] = core::array::from_fn(|x| {
            let [r, g, b, a] = ramp(x, 256);
            [r * a, g * a, b * a, a].map(v3d::window::half)
        });
        let mut reference = [0; PIXELS];
        for x in 0..SIDE {
            let [r, g, b, a] = ramp(x, SIDE);
            let linear = [r, g, b].map(|v| v * v * v);
            let [r, g, b] = rows.map(|row| {
                let v = product(row, linear);
                let m = v.abs();
                let s = if m < 0.0031308 {
                    12.92 * m
                } else {
                    1.055 * m.powf(1. / 2.4) - 0.055
                };
                s.copysign(v).clamp(0., 1.) * a
            });
            let pixel = u32::from_le_bytes([b, g, r, a].map(|v| (v * 255. + 0.5) as u8));
            for row in reference.as_chunks_mut::<SIDE>().0 {
                row[x] = pixel;
            }
        }
        if !self.write(&src, &texels) {
            return 2;
        }
        // The BO is one page, but the client describes just the ramp row.
        src.surface.len = 2048;
        let texture = Source {
            fmt: 6,
            normalized: 1,
            linear: 1,
            program: 2 | 1 << 5 | 6 << 10,
            parameters: params.as_ptr(),
            clamp: 1,
            ..src.surface.clone()
        };
        if !self.render(
            ClientDraw {
                dst: dst.surface.clone(),
                op: 1,
                textures: [texture, Source::default()],
                ..ClientDraw::default()
            },
            [0, 0, 64, 64],
            true,
        ) {
            return 2;
        }
        let passed = self.connection.is_none()
            || blur::compare(
                "gradient with a colour program",
                self.output(&dst),
                &reference,
            );
        self.release([src, dst]);
        if passed {
            println!("PASS gradient with a colour program");
        }
        (!passed).into()
    }

    pub(super) fn hdr(&self) -> i32 {
        (!self.hdr_window() || !self.ten_bit_image() || !self.hdr10_display() || !self.tint())
            .into()
    }

    fn hdr_window(&self) -> bool {
        let (Some(src), Some(mut dst)) = (
            self.desktop(c"hdr window", 8),
            self.desktop(c"hdr desktop", 8),
        ) else {
            return false;
        };
        let rows = [[0.5, 0.25, 0.25], [-0.25, 1.25, 0.], [0., 0.5, 0.75]];
        let mut params = [0.; PARAMS];
        matrix(&mut params, 0, rows);
        let input: [[u16; 4]; PIXELS] = core::array::from_fn(|i| {
            [
                4. * (i % 64) as f32 / 64.,
                4. * (i / 64) as f32 / 64.,
                1.5,
                if i & 1 != 0 { 0. } else { 0.5 },
            ]
            .map(v3d::window::half)
        });
        if !self.write(&src, &input) {
            return false;
        }
        dst.surface.fmt = 5;
        let texture = Source {
            fmt: 6,
            program: 1,
            parameters: params.as_ptr(),
            ..src.surface.clone()
        };
        if !self.render(
            ClientDraw {
                dst: dst.surface.clone(),
                op: 1,
                inputs: [1, 0],
                textures: [texture, Source::default()],
                write_mask: 15,
                unbounded: 1,
                ..ClientDraw::default()
            },
            [0, 0, 64, 64],
            false,
        ) {
            return false;
        }
        let mut passed = true;
        if self.connection.is_some() {
            for (i, pixel) in self.output::<[u16; 4]>(&dst).iter().enumerate() {
                let [r, g, b, _] = input[i].map(v3d::window::decode_half);
                let got = pixel.map(v3d::window::decode_half);
                for (c, row) in rows.iter().enumerate() {
                    let want = product(*row, [r, g, b]);
                    if (got[c] - want).abs() > 0.01 && passed {
                        println!("{i}.{c}: got {}, expected {want}", got[c]);
                        passed = false;
                    }
                }
                if got[3] != 1. && passed {
                    println!("{i}: alpha {}", got[3]);
                    passed = false;
                }
            }
        }
        self.release([src, dst]);
        println!(
            "{} opaque window on an HDR desktop",
            if passed { "PASS" } else { "FAIL" }
        );
        passed
    }

    fn ten_bit_image(&self) -> bool {
        let (Some(src), Some(mut dst)) = (
            self.desktop(c"10-bit image", 4),
            self.desktop(c"desktop", 8),
        ) else {
            return false;
        };
        let input: [u32; PIXELS] = core::array::from_fn(|i| {
            let i = i as u32;
            ((i * 1023 / 4095) << 20) | ((1023 - i % 1024) << 10) | (i * 7 % 1024) | (3 << 30)
        });
        if !self.write(&src, &input) {
            return false;
        }
        dst.surface.fmt = 5;
        let texture = Source {
            fmt: 11,
            ..src.surface.clone()
        };
        if !self.render(
            ClientDraw {
                dst: dst.surface.clone(),
                op: 1,
                textures: [texture, Source::default()],
                write_mask: 15,
                ..ClientDraw::default()
            },
            [0, 0, 64, 64],
            false,
        ) {
            return false;
        }
        let mut passed = true;
        if self.connection.is_some() {
            for (i, pixel) in self.output::<[u16; 4]>(&dst).iter().enumerate() {
                for (c, got) in pixel.map(v3d::window::decode_half).into_iter().enumerate() {
                    let want = if c == 3 {
                        1.
                    } else {
                        ((input[i] >> (20 - 10 * c)) & 1023) as f32 / 1023.
                    };
                    if (got - want).abs() > 0.0006 && passed {
                        println!("{i}.{c}: got {got}, expected {want}");
                        passed = false;
                    }
                }
            }
        }
        self.release([src, dst]);
        println!("{} 10-bit image", if passed { "PASS" } else { "FAIL" });
        passed
    }
}
