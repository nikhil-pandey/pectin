//! Pitched texture fixtures and CPU sampling model measured on Apple GPUs.
//! Keep the reference independent of the compiler's texture lowering.
use super::super::device::Buffer;
use super::{Random, Run};
use crate::pass::Texture;
use pectin_graphics_layout::image::decode_half;

pub(super) struct Image {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) pitch: u32,
    pub(super) format: u32,
    pub(super) bpp: u32,
    buffer: Buffer,
}

impl Image {
    pub(super) fn new(run: &Run, width: u32, height: u32, format: u32) -> Self {
        let bpp = match format {
            115 => 8,
            125 => 16,
            10 => 1,
            240 | 241 | 543 => 2,
            _ => 4,
        };
        let pitch = (width * bpp).next_multiple_of(64);
        let rows = if format == 543 {
            height + height / 2
        } else {
            height
        };
        let mut buffer = run.buffer(pitch * rows, c"test_tex").expect("test texture");
        buffer.fill(0);
        Self {
            width,
            height,
            pitch,
            format,
            bpp,
            buffer,
        }
    }

    pub(super) fn binding(&self) -> Texture {
        let (handle, va) = self.buffer.address();
        let mut texture = Texture {
            handle,
            va,
            width: self.width,
            height: self.height,
            pitch: self.pitch,
            pixel_format: self.format,
            ..Texture::default()
        };
        if self.format == 543 {
            texture.levels = 2;
            texture.level_offset[1] = self.pitch * self.height;
            texture.level_pitch[1] = self.pitch;
        }
        texture
    }

    pub(super) fn write_row(&mut self, y: usize, bytes: &[u8]) {
        assert_eq!(bytes.len(), (self.width * self.bpp) as usize);
        self.buffer.write_at(y * self.pitch as usize, bytes);
    }

    pub(super) fn randomize(&mut self, random: &mut Random) {
        // The subsampled cases fill even the spare rows from page rounding.
        // They advance the common random stream once for every active byte.
        let rows = match self.format {
            240 | 241 | 543 => self.buffer.capacity() / self.pitch,
            _ => self.height,
        };
        let mut row = vec![0; (self.width * self.bpp) as usize];
        for y in 0..rows {
            for (x, byte) in row.iter_mut().enumerate() {
                *byte = if self.format == 115 && x % 2 == 1 {
                    0x38
                } else {
                    random.word() as u8
                };
            }
            self.write_row(y as usize, &row);
        }
    }

    pub(super) fn bytes(&self) -> &[u8] {
        // SAFETY: Creation clears all logical rows including their padding.
        // Each GPU access is synchronous and excludes CPU readers.
        unsafe { self.buffer.bytes() }
    }

    pub(super) fn retain(self) {
        self.buffer.retain();
    }

    pub(super) fn texel(&self, x: u32, y: u32) -> [f32; 4] {
        let row = &self.bytes()[(y * self.pitch) as usize..];
        let pixel = &row[(x * self.bpp) as usize..];
        match self.format {
            70 => core::array::from_fn(|i| pixel[i] as f32 / 255.),
            80 => [2, 1, 0, 3].map(|i| pixel[i] as f32 / 255.),
            115 => core::array::from_fn(|i| {
                decode_half(u16::from_ne_bytes(pixel.as_chunks::<2>().0[i]))
            }),
            125 => core::array::from_fn(|i| f32::from_ne_bytes(pixel.as_chunks::<4>().0[i])),
            240 | 241 => {
                // 3/4 of this pair plus 1/4 of its left (even x) or right
                // (odd x) neighbor. Clamp the first and last pair.
                let pair = x / 2;
                let other = if x % 2 == 1 {
                    (pair + 1).min((self.width - 1) / 2)
                } else {
                    pair.saturating_sub(1)
                };
                let a = &row[(pair * 4) as usize..];
                let b = &row[(other * 4) as usize..];
                let cb = usize::from(self.format == 240);
                let luma = 1 - cb + (x % 2) as usize * 2;
                let chroma = |i: usize| (0.75 * a[i] as f32 + 0.25 * b[i] as f32) / 255.;
                [chroma(cb + 2), a[luma] as f32 / 255., chroma(cb), 1.]
            }
            543 => {
                let plane = &self.bytes()[(self.height * self.pitch) as usize..];
                let cx = (x as f32 + 0.5) / 2. - 0.5;
                let cy = (y as f32 + 0.5) / 2. - 0.5;
                let mut sum = [0.; 2];
                for i in 0..4 {
                    let ix = cx.floor() as i32 + (i & 1);
                    let iy = cy.floor() as i32 + (i >> 1);
                    let px = ix.clamp(0, self.width as i32 / 2 - 1) as u32;
                    let py = iy.clamp(0, self.height as i32 / 2 - 1) as u32;
                    let offset = (py * self.pitch + px * 4) as usize;
                    let weight = (1. - (cx - ix as f32).abs()) * (1. - (cy - iy as f32).abs());
                    for (s, &bytes) in sum.iter_mut().zip(plane[offset..].as_chunks::<2>().0) {
                        *s += weight * (u16::from_ne_bytes(bytes) >> 6) as f32;
                    }
                }
                let luma = u16::from_ne_bytes([pixel[0], pixel[1]]) >> 6;
                [sum[1] / 1023., luma as f32 / 1023., sum[0] / 1023., 1.]
            }
            _ => [0.; 4],
        }
    }

    pub(super) fn sample(&self, u: f32, v: f32, linear: bool, repeat: bool) -> [f32; 4] {
        let offset = if linear { 0.5 } else { 0. };
        let (u, v) = (u - offset, v - offset);
        let (left, top) = (u.floor(), v.floor());
        let (a, b) = (u - left, v - top);
        let count = if linear { 2 } else { 1 };
        let (width, height) = (self.width as i32, self.height as i32);
        let mut sum = [0.; 4];
        for j in 0..count {
            for i in 0..count {
                let (x, y) = (left as i32 + i, top as i32 + j);
                let weight = if linear {
                    (if i == 0 { 1. - a } else { a }) * (if j == 0 { 1. - b } else { b })
                } else {
                    1.
                };
                let color = if repeat {
                    self.texel(x.rem_euclid(width) as u32, y.rem_euclid(height) as u32)
                } else if matches!(self.format, 240 | 241 | 543) {
                    // The measured Apple clamp-to-zero behavior is edge
                    // clamping for these subsampled formats.
                    self.texel(x.clamp(0, width - 1) as u32, y.clamp(0, height - 1) as u32)
                } else if (0..width).contains(&x) && (0..height).contains(&y) {
                    self.texel(x as u32, y as u32)
                } else {
                    [0.; 4]
                };
                for (s, c) in sum.iter_mut().zip(color) {
                    *s += weight * c;
                }
            }
        }
        sum
    }
}
