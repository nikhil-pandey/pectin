//! Fixed RGBA8 texture layout and sampling from graphics/metal/renderer/texture.h
//! at ae766158. The fixed pipeline retains Cam396's Project Malum credit.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

use crate::fixed_draw::{Allocation, Stream};
use crate::transfer::TfuJob;
use pectin_graphics_layout::{PAGE_BYTES, align, blocks};

#[repr(C)]
#[cfg_attr(
    any(feature = "fixed-test", feature = "fixed-scene"),
    derive(Clone, Copy)
)]
pub(crate) struct Texture {
    pub width: u32,
    pub height: u32,
    pub last_level: u32,
    pub rows: u32,
    pub xor_rows: bool,
}

#[repr(C)]
pub(crate) struct Surface {
    pub base: u32,
    pub bytes: u32,
}

#[repr(C)]
pub(crate) struct Sampler {
    pub record: Allocation,
    pub used: u32,
    pub filter: u32,
    pub max_lod: f32,
    pub wrap: u8,
    pub nearest: bool,
    pub mip_nearest: bool,
    pub anisotropy: bool,
}

pub(crate) fn mip_count(width: u32, height: u32) -> u32 {
    if !width.is_power_of_two() || !height.is_power_of_two() {
        return 0;
    }
    let mut side = width.min(height);
    let mut levels = 0;
    while side > 16 && levels < 6 {
        side /= 2;
        levels += 1;
    }
    levels
}

impl Texture {
    pub fn new(width: u32, height: u32, last_level: u32) -> Self {
        // A 4x4 RGBA8 utile occupies one quarter of an 8x8 UIF block.
        // This fixed pipeline uses the unpadded row count for XOR selection.
        let rows = blocks(height, 8);
        Self {
            width,
            height,
            last_level,
            rows,
            xor_rows: rows.is_multiple_of(16),
        }
    }

    pub fn surface(self) -> Surface {
        // The TFU lays out the smaller images before the page-aligned base.
        // Keep the original 32-bit products and sums, including the guard page.
        let mut prefix = 0_u32;
        let mut width = self.width;
        let mut height = self.height;
        for level in 1..=self.last_level {
            width = (width / 2).max(1);
            height = (height / 2).max(1);
            let (columns, rows) = match (width, height) {
                (..=4, _) | (_, ..=4) => (4, 4),
                (..=8, _) => (8, 8),
                (..=16, _) => (16, 8),
                _ => (32, 8),
            };
            let pitch = align(width, columns);
            let padded = align(height, rows);
            let mut bytes = 4_u32.wrapping_mul(pitch).wrapping_mul(padded);
            if level == 1 && pitch > 32 && padded > 116 {
                bytes = align(bytes, PAGE_BYTES);
            }
            prefix = prefix.wrapping_add(bytes);
        }
        let base = align(prefix, PAGE_BYTES);
        let image = align(self.width, 32)
            .wrapping_mul(self.rows)
            .wrapping_mul(32);
        Surface {
            base,
            bytes: base.wrapping_add(image).wrapping_add(PAGE_BYTES),
        }
    }

    // V3D 7.1 raster input and UIF output. The C adapter checks the Mesa
    // fields and the native caller supplies the source pitch in words.
    pub fn transfer(self, source: u32, destination: u32, pitch: u32) -> TfuJob {
        let format = if self.xor_rows { 7 } else { 6 };
        TfuJob {
            icfg: 4 << 16,
            iia: source,
            iis: pitch & 0xffff,
            ioa: destination,
            ios: (self.height << 16) | (self.width & 0xffff),
            ioc: (self.rows << 16) | (format << 12) | ((self.last_level & 15) << 4),
            ..TfuJob::default()
        }
    }

    pub fn sampler(self, mut stream: Stream, linear: bool, clamp: bool) -> Sampler {
        let record = stream.allocate(32, 64);
        Sampler {
            record,
            used: stream.used,
            filter: record.address.wrapping_add(32),
            max_lod: self.last_level as f32,
            wrap: u8::from(clamp),
            nearest: !linear,
            mip_nearest: self.last_level == 0,
            anisotropy: linear && self.last_level != 0,
        }
    }
}
