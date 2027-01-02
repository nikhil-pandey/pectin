//! Four asynchronous copies, including a dependency on the first target.
use super::super::entry_ffi;
use super::super::frame::{compare_region, texel};
use super::super::offline::{Gpu, Image};
use super::super::vectors::{Counts, grid};
use super::compare::{Half, floats};
use super::float::bgra;
use crate::drawing_ffi::{ClientDraw, Source};
use crate::stage;
use std::vec::Vec;

struct Copy<'a> {
    dst: &'a Image,
    src: &'a Source,
    bounds: [i32; 4],
    origin: [f32; 2],
    range: [f32; 4],
    edge: i32,
}

impl Copy<'_> {
    fn queue(self, gpu: &Gpu) -> i32 {
        let [x0, y0, x1, y1] = self.bounds;
        let [u, v] = self.origin;
        let vertices =
            [(x0, y0), (x1, y0), (x0, y1), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| {
                [
                    x as f32,
                    y as f32,
                    u + (x - x0) as f32,
                    v + (y - y0) as f32,
                    0.,
                    0.,
                    1.,
                    1.,
                    1.,
                    1.,
                ]
            });
        let mut source = self.src.clone();
        source.normalized = 0;
        source.linear = 0;
        gpu.queue_strip(
            ClientDraw {
                dst: self.dst.surface.clone(),
                op: stage::COPY_CLAMP,
                textures: [source, Source::default()],
                write_mask: 15,
                copy_rc: self.range,
                copy_edge: self.edge,
                clip_x0: x0,
                clip_y0: y0,
                clip_x1: x1,
                clip_y1: y1,
                ..ClientDraw::default()
            },
            &vertices,
        )
    }
}

pub(super) struct Blits {
    targets: [Image; 4],
    first: Vec<u32>,
    mip: Vec<u32>,
    raw: Vec<Half>,
    capture: Vec<u32>,
}

fn mirror(mut value: i32, lo: i32, hi: i32) -> usize {
    if value < lo {
        value = 2 * lo - value;
    }
    if value > hi {
        value = 2 * hi - value;
    }
    value.clamp(lo, hi) as usize
}

impl Blits {
    pub(super) fn allocate(gpu: &Gpu) -> Result<[Image; 4], i32> {
        Ok([
            gpu.layer(c"p5_blit_bgra", 64, 64, 4)?,
            gpu.layer(c"p5_mip_bgra", 64, 64, 4)?,
            gpu.layer(c"p5_blit_f16", 64, 64, 8)?,
            gpu.layer(c"p5_cap_bgra", 64, 64, 4)?,
        ])
    }

    pub(super) fn render(
        gpu: &Gpu,
        counts: &mut Counts,
        mut targets: [Image; 4],
        texture: &Source,
        distance: &Source,
        reference: &[Half],
    ) -> Self {
        targets[2].surface.fmt = 5;
        for (image, fill) in targets.iter_mut().zip([0xaa, 0x55, 0x33, 0x77]) {
            // SAFETY: The fresh mappings are disjoint, mapped for their
            // declared byte lengths and have not entered any GPU queue.
            unsafe {
                image.base().write_bytes(fill, image.surface.len as usize);
            }
        }
        let [color, mipmap, raw_target, captured] = &targets;
        let clear = [0.2, 0.4, 0.6, 0.8];
        counts.queued += i32::from(gpu.clear(&color.surface, clear));
        counts.queued += Copy {
            dst: color,
            src: texture,
            bounds: [10, 12, 42, 40],
            origin: [8., 6.],
            range: [0., 0., 63., 63.],
            edge: 1,
        }
        .queue(gpu);
        let first = grid(64, 64, |x, y| {
            if (10..42).contains(&x) && (12..40).contains(&y) {
                texel(x - 2, y - 6)
            } else {
                bgra(clear)
            }
        });
        entry_ffi::end_encoding();

        counts.queued += i32::from(gpu.clear(&mipmap.surface, [0.1, 0.1, 0.1, 1.]));
        counts.queued += Copy {
            dst: mipmap,
            src: texture,
            bounds: [0, 0, 64, 32],
            origin: [-8., -6.],
            range: [4., 4., 40., 22.],
            edge: 0,
        }
        .queue(gpu);
        counts.queued += Copy {
            dst: mipmap,
            src: texture,
            bounds: [0, 32, 64, 64],
            origin: [-10., -6.],
            range: [6., 6., 34., 26.],
            edge: 2,
        }
        .queue(gpu);
        let mip = grid(64, 64, |x, y| {
            if y < 32 {
                if (12..=48).contains(&x) && (10..=28).contains(&y) {
                    texel(x - 8, y - 6)
                } else {
                    0
                }
            } else {
                texel(mirror(x as i32 - 10, 6, 34), mirror(y as i32 - 38, 6, 26))
            }
        });
        entry_ffi::end_encoding();

        counts.queued += i32::from(gpu.clear(&raw_target.surface, [0.; 4]));
        counts.queued += Copy {
            dst: raw_target,
            src: distance,
            bounds: [12, 8, 52, 48],
            origin: [4., 10.],
            range: [0., 0., 63., 63.],
            edge: 1,
        }
        .queue(gpu);
        let raw = grid(64, 64, |x, y| {
            if (12..52).contains(&x) && (8..48).contains(&y) {
                reference[(y + 2) * 64 + x - 8]
            } else {
                [0; 4]
            }
        });
        entry_ffi::end_encoding();

        counts.queued += Copy {
            dst: captured,
            src: &color.surface,
            bounds: [0, 0, 64, 64],
            origin: [-4.25, -3.75],
            range: [2.5, 1.5, 48.5, 44.5],
            edge: 3,
        }
        .queue(gpu);
        let capture = grid(64, 64, |x, y| {
            let ix = (x as f32 + 0.5 - 4.25).clamp(2.5, 48.5).floor() as usize;
            let iy = (y as f32 + 0.5 - 3.75).clamp(1.5, 44.5).floor() as usize;
            first[iy * 64 + ix]
        });
        entry_ffi::end_encoding();
        counts.expected += 8;
        Self {
            targets,
            first,
            mip,
            raw,
            capture,
        }
    }

    pub(super) fn compare(&self) -> bool {
        let region = |index: usize, label, expected: &[u32]| {
            // SAFETY: The full batch has retired all 64x64 targets.
            let pixels = unsafe { self.targets[index].pixels::<u32>(4096) };
            compare_region(label, pixels, expected, 64, [0, 0, 64, 64], 1)
        };
        let mut failed = region(0, "p5 clear+blit bgra", &self.first);
        failed |= region(1, "p5 mip zero+mirror", &self.mip);
        failed |= floats(
            "p5 clear+blit f16raw",
            &self.targets[2],
            &self.raw,
            [0, 0, 64, 64],
            [0.1; 4],
        );
        failed |= region(3, "p5 cap async chain", &self.capture);
        failed
    }
}
