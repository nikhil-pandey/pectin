//! Texture selection in graphics/metal/device.m and graphics/compositor/mfws_glue.inc at 326e738.
#![forbid(unsafe_code)]

use crate::math_ffi::{affine, finite, log2f};
use crate::texture::MAX_LEVELS;
use core::mem::MaybeUninit;

#[repr(C)]
pub(crate) struct Storage<'a> {
    pub base: *const u8,
    pub pitch: usize,
    pub width: usize,
    pub height: usize,
    pub levels: usize,
    pub offsets: &'a [usize; MAX_LEVELS],
    pub pitches: &'a [usize; MAX_LEVELS],
}

#[repr(C)]
pub(crate) struct Level {
    pub offset: usize,
    pub pitch: usize,
    pub width: usize,
    pub height: usize,
}

impl Storage<'_> {
    pub(crate) fn level(&self, index: usize) -> Option<Level> {
        if self.base.is_null() {
            return None;
        }
        if index == 0 {
            // IOSurface and buffer textures can have no mip table.
            return Some(Level {
                offset: 0,
                pitch: self.pitch,
                width: self.width,
                height: self.height,
            });
        }
        if index >= self.levels || index >= MAX_LEVELS {
            return None;
        }
        Some(Level {
            offset: self.offsets[index],
            pitch: self.pitches[index],
            width: (self.width >> index).max(1),
            height: (self.height >> index).max(1),
        })
    }

    // AIR bindings describe the BO directly, even without a CPU mapping.
    pub(crate) fn bind(
        &self,
        base: u32,
        pitch: u32,
        levels: &mut MaybeUninit<u32>,
        offsets: &mut [MaybeUninit<u32>; MAX_LEVELS],
        pitches: &mut [MaybeUninit<u32>; MAX_LEVELS],
    ) {
        if self.levels <= 1 {
            return;
        }
        levels.write(self.levels as u32);
        offsets[0].write(base);
        pitches[0].write(pitch);
        for index in 1..self.levels.min(MAX_LEVELS) {
            offsets[index].write(base.wrapping_add(self.offsets[index] as u32));
            pitches[index].write(self.pitches[index] as u32);
        }
    }

    pub(crate) fn surface(&self, base: u32, index: usize, mix: f32) -> SurfaceLevels {
        let Some(level) = self.level(index) else {
            return SurfaceLevels::default();
        };
        let mut result = SurfaceLevels {
            valid: true,
            offset: base.wrapping_add(level.offset as u32),
            width: level.width as u32,
            height: level.height as u32,
            pitch: level.pitch as u32,
            ..SurfaceLevels::default()
        };
        if mix > 0.0
            && let Some(next) = self.level(index + 1)
        {
            result.next_offset = next.offset.wrapping_sub(level.offset) as u32;
            result.next_width = next.width as u32;
            result.next_height = next.height as u32;
            result.next_pitch = next.pitch as u32;
            result.mix = mix;
        }
        result
    }
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct SurfaceLevels {
    pub offset: u32,
    pub width: u32,
    pub height: u32,
    pub pitch: u32,
    pub next_offset: u32,
    pub next_width: u32,
    pub next_height: u32,
    pub next_pitch: u32,
    pub mix: f32,
    pub valid: bool,
}

#[repr(C)]
pub(crate) struct Filter {
    pub normalized: i32,
    pub linear: i32,
    pub min_linear: u8,
    pub mag_linear: u8,
    pub mip: u8,
    pub valid: bool,
    pub min_lod: f32,
    pub max_lod: f32,
}

#[repr(C)]
pub(crate) struct Texture {
    pub base: *const u8,
    pub pitch: usize,
    pub len: usize,
    pub width: i32,
    pub height: i32,
    pub pixel: usize,
    pub alpha: *const u8,
    pub alpha_pitch: usize,
    pub alpha_len: usize,
    pub normalized: i32,
    pub linear: i32,
    pub level: i32,
    pub mix: f32,
    pub alpha_only: i32,
}

impl Texture {
    pub(crate) fn initialize(
        &mut self,
        storage: Storage<'_>,
        bytes: usize,
        pixel: usize,
        bpp: usize,
        alpha: (*const u8, usize, usize),
        filter: Filter,
    ) -> bool {
        if storage.base.is_null()
            || storage.width == 0
            || storage.height == 0
            || storage.pitch == 0
            || bytes == 0
            || !matches!(bpp, 1 | 2 | 4 | 8)
        {
            return false;
        }
        self.base = storage.base;
        self.pitch = storage.pitch;
        self.len = bytes;
        self.width = storage.width as i32;
        self.height = storage.height as i32;
        self.pixel = pixel;
        (self.alpha, self.alpha_pitch, self.alpha_len) = alpha;
        self.normalized = if filter.valid { filter.normalized } else { -1 };
        self.linear = filter.linear;
        true
    }

    pub(crate) fn filter<'a>(
        &mut self,
        storage: Storage<'_>,
        has_alpha: bool,
        filter: Filter,
        triangles: impl Iterator<Item = [&'a Vertex; 3]>,
        second: bool,
    ) {
        if !filter.valid {
            return;
        }
        let mips = filter.mip != 0 && storage.levels > 1 && self.normalized != 0 && !has_alpha;
        if !mips && filter.min_linear == filter.mag_linear {
            return;
        }
        let mut lod = self.lod(triangles, second);
        // Preserve both ordered comparisons for NaNs and reversed limits.
        if lod < filter.min_lod {
            lod = filter.min_lod;
        }
        if lod > filter.max_lod {
            lod = filter.max_lod;
        }
        self.linear = i32::from(if lod > 0.0 {
            filter.min_linear
        } else {
            filter.mag_linear
        });
        if !mips || lod <= 0.0 {
            return;
        }
        let last = (storage.levels - 1) as f32;
        if lod > last {
            lod = last;
        }
        let (index, mut mix) = if filter.mip == 1 {
            ((lod + 0.5) as i32, 0.0)
        } else {
            let index = lod as i32;
            (index, lod - index as f32)
        };
        if mix < 1.0 / 256.0 || self.linear == 0 {
            mix = 0.0;
        }
        let Some(level) = storage.level(index as usize) else {
            return;
        };
        self.base = storage.base.wrapping_add(level.offset);
        self.pitch = level.pitch;
        self.len = level.pitch.wrapping_mul(level.height);
        self.width = level.width as i32;
        self.height = level.height as i32;
        self.level = index;
        self.mix = mix;
    }

    // QuartzCore and SkyLight images have one scale. Measure the denser
    // screen axis of the first triangle with the greatest absolute area.
    fn lod<'a>(&self, triangles: impl Iterator<Item = [&'a Vertex; 3]>, second: bool) -> f32 {
        let [tw, th] = if self.normalized != 0 {
            [self.width as f32, self.height as f32]
        } else {
            [1.0, 1.0]
        };
        let slot = usize::from(second);
        let mut largest = 0.0;
        let mut density = 1.0;
        for [a, b, c] in triangles {
            let [x1, y1] = [b.x - a.x, b.y - a.y];
            let [x2, y2] = [c.x - a.x, c.y - a.y];
            let area = affine(-(x2 * y1), x1, y2);
            let size = area.abs();
            if size <= largest || size.is_nan() {
                continue;
            }
            let [u, v] = a.uv[slot];
            let [u1, v1] = [tw * (b.uv[slot][0] - u), th * (b.uv[slot][1] - v)];
            let [u2, v2] = [tw * (c.uv[slot][0] - u), th * (c.uv[slot][1] - v)];
            let ux = affine(-(u2 * y1), u1, y2) / area;
            let vx = affine(-(v2 * y1), v1, y2) / area;
            let uy = affine(-(u1 * x2), u2, x1) / area;
            let vy = affine(-(v1 * x2), v2, x1) / area;
            let dx = affine(vx * vx, ux, ux);
            let dy = affine(vy * vy, uy, uy);
            largest = size;
            density = if dx > dy { dx } else { dy };
        }
        if density > 0.0 && finite(density) {
            0.5 * log2f(density)
        } else {
            0.0
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Vertex {
    pub x: f32,
    pub y: f32,
    pub uv: [[f32; 2]; 2],
    pub color: [MaybeUninit<f32>; 4],
}
