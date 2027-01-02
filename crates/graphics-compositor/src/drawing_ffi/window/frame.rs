//! Basic WindowServer pictures, the four-position probe and the final BGRA frame.
use super::offline::{Gpu, Image};
use super::reference::{pack, unpack};
use super::{entry_ffi, v3d};
use crate::drawing_ffi::{ClientDraw, Source, submit};
use core::ptr::{from_ref, null_mut};
use std::{println, vec};

const WIDTH: usize = 640;
const HEIGHT: usize = 480;
const PIXELS: usize = WIDTH * HEIGHT;
const SIDE: usize = 64;
const BACKGROUND: u32 = 0xff203040;
pub(super) type Vertex = [f32; 10];

#[derive(Clone, Copy)]
enum Draw {
    Red,
    ClippedWhite,
    Nearest,
    Tinted,
    Glyph,
    Masked,
    Shadow,
}
use Draw::*;

const DRAWS: [Draw; 7] = [Red, ClippedWhite, Nearest, Tinted, Glyph, Masked, Shadow];

pub(super) fn texel(x: usize, y: usize) -> u32 {
    u32::from_le_bytes([(4 * x) as u8, (4 * y) as u8, (4 * (x ^ y)) as u8, 255])
}

fn mask(x: usize, y: usize) -> u8 {
    (4 * x + y) as u8
}

pub(super) fn close(got: u32, want: u32, tolerance: u8) -> bool {
    got.to_le_bytes()
        .into_iter()
        .zip(want.to_le_bytes())
        .all(|(a, b)| a.abs_diff(b) <= tolerance)
}

impl Draw {
    fn region(self) -> [usize; 4] {
        match self {
            Red => [16, 16, 116, 66],
            ClippedWhite => [100, 40, 180, 100],
            Nearest => [300, 20, 364, 84],
            Tinted => [400, 20, 464, 84],
            Glyph => [20, 200, 84, 264],
            Masked => [120, 200, 184, 264],
            Shadow => [220, 200, 284, 264],
        }
    }

    fn reference(self, pixels: &mut [u32]) {
        let [x0, y0, x1, y1] = self.region();
        for y in y0..y1 {
            for x in x0..x1 {
                let pixel = &mut pixels[y * WIDTH + x];
                let dst = unpack(*pixel, 0);
                let (u, v) = (x - x0, y - y0);
                *pixel = match self {
                    Red => pack([1., 0., 0., 1.], 0),
                    ClippedWhite => pack(dst.map(|c| 0.5 + c * 0.5), 0),
                    Nearest => texel(u, v),
                    Tinted => pack(unpack(texel(u, v), 0).map(|c| c * 0.5), 0),
                    Glyph | Masked | Shadow => {
                        let src = match self {
                            Glyph => [0., 1., 0., 1.],
                            Shadow => [0., 0., 0., 1.],
                            _ => unpack(texel(u, v), 0),
                        };
                        let m = f32::from(mask(u, v)) / 255.;
                        pack(core::array::from_fn(|i| src[i] * m + dst[i] * (1. - m)), 0)
                    }
                };
            }
        }
    }

    fn queue(self, gpu: &Gpu, target: &Image, texture: &Image, alpha: &Image) -> i32 {
        let [x0, y0, mut x1, y1] = self.region();
        if matches!(self, ClippedWhite) {
            // The actual rectangle extends 40 pixels past the scissor.
            x1 = 220;
        }
        let [r, g, b, a] = match self {
            Red => [1., 0., 0., 1.],
            ClippedWhite | Tinted => [0.5; 4],
            Glyph => [0., 1., 0., 1.],
            _ => [1.; 4],
        };
        let uv = match self {
            Red | ClippedWhite => 0.,
            Tinted | Masked => 1.,
            _ => SIDE as f32,
        };
        let strip = [
            (x0, y0, 0., 0.),
            (x1, y0, uv, 0.),
            (x0, y1, 0., uv),
            (x1, y1, uv, uv),
        ]
        .map(|(x, y, u, v)| [x as f32, y as f32, u, v, u, v, r, g, b, a]);
        let triangles = [0, 1, 2, 2, 1, 3].map(|i| strip[i]);
        let mut textures = [Source::default(), Source::default()];
        let fs = match self {
            Red | ClippedWhite => 1,
            Nearest | Tinted => {
                textures[0] = texture.surface.clone();
                textures[0].linear = matches!(self, Tinted).into();
                textures[0].normalized = matches!(self, Tinted).into();
                2
            }
            Glyph | Shadow => {
                textures[0] = alpha.surface.clone();
                if matches!(self, Glyph) { 3 } else { 5 }
            }
            Masked => {
                textures = [texture.surface.clone(), alpha.surface.clone()];
                for surface in &mut textures {
                    surface.normalized = 1;
                }
                4
            }
        };
        let draw = ClientDraw {
            dst: target.surface.clone(),
            fs,
            textures,
            blend: (!matches!(self, Red | Tinted)).into(),
            clip_x1: if matches!(self, ClippedWhite) {
                180
            } else {
                WIDTH as i32
            },
            clip_y1: HEIGHT as i32,
            ..ClientDraw::default()
        };
        if matches!(self, Glyph) {
            gpu.queue_frame(draw, &triangles)
        } else {
            gpu.queue_frame(draw, &strip)
        }
    }
}

fn report(actual: &[u32], expected: &[u32]) -> bool {
    for (index, draw) in DRAWS.into_iter().enumerate() {
        let [x0, y0, x1, y1] = draw.region();
        let mut wrong = 0;
        let mut first = None;
        for y in y0..y1 {
            for x in x0..x1 {
                let offset = y * WIDTH + x;
                let (got, want) = (actual[offset], expected[offset]);
                if !close(got, want, 2) {
                    first.get_or_insert((got, want));
                    wrong += 1;
                }
            }
        }
        let number = index + 1;
        let count = (x1 - x0) * (y1 - y0);
        if let Some((got, want)) = first {
            println!(
                "  draw {number}: {wrong} of {count} wrong (first: got 0x{got:08x} want 0x{want:08x})"
            );
        } else {
            println!("  draw {number}: 0 of {count} wrong");
        }
    }
    let mut bad = 0;
    for (index, (&got, &want)) in actual.iter().zip(expected).enumerate() {
        if !close(got, want, 2) {
            if bad < 12 {
                println!(
                    "  mismatch ({},{}): got 0x{got:08x} want 0x{want:08x}",
                    index % WIDTH,
                    index / WIDTH
                );
            }
            bad += 1;
        }
    }
    let status = if bad == 0 { "PASS" } else { "FAIL" };
    println!("{status}: {bad} of {PIXELS} pixels differ by more than 2");
    // SAFETY: The initialized u32 slice has no padding and the mapping stays
    // exclusively readable through this synchronous diagnostic file write.
    let bytes = unsafe {
        core::slice::from_raw_parts(actual.as_ptr().cast::<u8>(), core::mem::size_of_val(actual))
    };
    let _ = std::fs::write("mfws-test.bgra", bytes);
    bad == 0
}

impl Gpu {
    pub(super) fn queue_strip(&self, mut draw: ClientDraw, vertices: &[Vertex]) -> i32 {
        draw.verts = vertices.as_ptr().cast();
        draw.count = vertices.len() as u32;
        draw.strip = (vertices.len() == 4).into();
        // SAFETY: The descriptor and vertices live through synchronous staging.
        // The frame owns the destination and both GPU textures through flush.
        unsafe {
            submit(
                entry_ffi::draw_ops(),
                self.connection.unwrap_or(0),
                from_ref(&draw).cast(),
                null_mut(),
            )
        }
    }

    fn queue_frame(&self, draw: ClientDraw, vertices: &[Vertex]) -> i32 {
        let queued = self.queue_strip(draw, vertices);
        if std::env::var_os("FLUSH_EACH").is_some() {
            entry_ffi::flush_shared();
        }
        queued
    }

    fn probe(&self, target: &Image) {
        let positions = [(0, 0), (200, 200), (400, 300), (500, 40)];
        for (k, (x, y)) in positions.into_iter().enumerate() {
            let vertices = [(0, 0), (64, 0), (0, 64), (64, 64)].map(|(dx, dy)| {
                [
                    (x + dx) as f32,
                    (y + dy) as f32,
                    0.125,
                    0.25,
                    0.375,
                    0.5,
                    0.625,
                    0.75,
                    0.875,
                    1.,
                ]
            });
            self.queue_frame(
                ClientDraw {
                    dst: target.surface.clone(),
                    fs: 1,
                    blend: (k == 3).into(),
                    clip_x1: WIDTH as i32,
                    clip_y1: HEIGHT as i32,
                    ..ClientDraw::default()
                },
                &vertices,
            );
        }
        entry_ffi::flush_shared();
        // SAFETY: The probe uses the initialized full frame and reads it
        // only after completing all four submissions.
        let pixels = unsafe {
            core::slice::from_raw_parts(v3d::window::mapping(target.buffer).cast::<u32>(), PIXELS)
        };
        for (k, (x, y)) in positions.into_iter().enumerate() {
            let mut drawn = 0;
            for row in y..y + SIDE {
                let start = row * WIDTH + x;
                drawn += pixels[start..start + SIDE]
                    .iter()
                    .filter(|&&pixel| close(pixel, 0xffa0bfdf, 2))
                    .count();
            }
            let center = pixels[(y + 32) * WIDTH + x + 32];
            println!("probe {k} at ({x},{y}): {drawn} of 4096 drawn, centre 0x{center:08x}");
        }
        println!(
            "{}",
            crate::runtime_ffi::statistics().text().to_string_lossy()
        );
    }

    pub(super) fn full_draws(&self, probe: bool) -> Result<bool, i32> {
        let target = self.image(
            c"target",
            WIDTH as u32,
            HEIGHT as u32,
            WIDTH as u32 * 4,
            4,
            PIXELS as u32 * 4,
        );
        let texture = self.image(c"tex", 64, 64, 256, 4, 64 * 256);
        let alpha = self.image(c"mask", 64, 64, 64, 1, 64 * 64);
        let (Some(target), Some(texture), Some(alpha)) = (target, texture, alpha) else {
            println!("FAIL BO allocation");
            return Err(2);
        };
        let mut expected = vec![BACKGROUND; PIXELS];
        // SAFETY: All three allocations are fresh, mapped and not submitted.
        // Each loop covers exactly the requested pitch times the row count.
        let frame = unsafe {
            let tex = v3d::window::mapping(texture.buffer).cast::<u32>();
            let coverage = v3d::window::mapping(alpha.buffer).cast::<u8>();
            for y in 0..SIDE {
                for x in 0..SIDE {
                    let offset = y * SIDE + x;
                    tex.add(offset).write(texel(x, y));
                    coverage.add(offset).write(mask(x, y));
                }
            }
            let frame = v3d::window::mapping(target.buffer).cast::<u32>();
            frame.copy_from_nonoverlapping(expected.as_ptr(), PIXELS);
            frame
        };
        if probe {
            self.probe(&target);
            return Ok(false);
        }
        let mut queued = 0;
        for draw in DRAWS {
            queued += draw.queue(self, &target, &texture, &alpha);
            draw.reference(&mut expected);
        }
        let failed = self.layers(&target, &texture, &alpha, &mut expected, queued)?;
        if self.connection.is_none() {
            return Ok(failed);
        }
        // SAFETY: The last GPU write to the full frame has retired.
        let actual = unsafe { core::slice::from_raw_parts(frame, PIXELS) };
        Ok(!report(actual, &expected) || failed)
    }
}

pub(super) fn compare_region(
    label: &str,
    actual: &[u32],
    expected: &[u32],
    pitch: usize,
    bounds: [usize; 4],
    tolerance: u8,
) -> bool {
    let [x0, y0, x1, y1] = bounds;
    let mut wrong = 0;
    let mut first = None;
    for y in y0..y1 {
        for x in x0..x1 {
            let index = y * pitch + x;
            let (got, want) = (actual[index], expected[index]);
            if !close(got, want, tolerance) {
                first.get_or_insert((x, y, got, want));
                wrong += 1;
            }
        }
    }
    let count = (x1 - x0) * (y1 - y0);
    if let Some((x, y, got, want)) = first {
        println!(
            "  {label:<22} {wrong:5} of {count:5} wrong (first ({x},{y}): got 0x{got:08x} want 0x{want:08x})"
        );
    } else {
        println!("  {label:<22} {wrong:5} of {count:5} wrong");
    }
    wrong != 0
}
