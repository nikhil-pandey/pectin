//! CPU desktop composition from graphics/metal/blit.h at 1082000a.
#![forbid(unsafe_code)]

use crate::layer::Layer;
use crate::pixels::{Pixel, bilerp};
use core::ops::Range;

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Bitmap {
    pub base: *mut u8,
    pub pitch: usize,
    pub length: usize,
    pub width: usize,
    pub height: usize,
    pub format: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Coverage {
    pub base: *const u8,
    pub pitch: usize,
    pub length: usize,
}

impl Coverage {
    pub fn row(self, y: usize, end: usize) -> Option<usize> {
        let start = y.checked_mul(self.pitch)?;
        (!self.base.is_null() && start <= self.length.checked_sub(end)?).then_some(start)
    }
}

#[repr(C)]
pub(crate) struct Clip {
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

pub(crate) struct Span {
    pub x: Range<usize>,
    pub y: Range<usize>,
}

impl Bitmap {
    pub fn bounds(&mut self) -> bool {
        let bytes = Pixel::new(self.format).bytes;
        if self.base.is_null() || self.pitch == 0 || bytes > 8 {
            return false;
        }
        self.width = self.width.min(self.pitch / bytes);
        self.height = self.height.min(self.length / self.pitch);
        self.width != 0 && self.height != 0
    }

    // Unlike a source read, a fill can include a partial final row if
    // the whole clipped span is present.
    pub fn fill_span(self, area: Layer) -> Option<Span> {
        let bytes = Pixel::new(self.format).bytes;
        if self.base.is_null() || self.pitch == 0 || bytes > 8 {
            return None;
        }
        let right = area
            .x
            .saturating_add(area.width)
            .min(self.width)
            .min(self.pitch / bytes);
        if right <= area.x {
            return None;
        }
        let rows = self.length.checked_sub(right * bytes)? / self.pitch + 1;
        let bottom = area
            .y
            .saturating_add(area.height)
            .min(self.height)
            .min(rows);
        Some(Span {
            x: area.x..right,
            y: area.y..bottom,
        })
    }

    pub fn blit_span(self, layer: &Layer, clip: Clip) -> Option<Span> {
        let x = clip.left.max(layer.x);
        let y = clip.top.max(layer.y);
        let right = layer
            .x
            .checked_add(layer.width)?
            .min(clip.right)
            .min(self.width);
        let bottom = layer
            .y
            .checked_add(layer.height)?
            .min(clip.bottom)
            .min(self.height);
        (right > x && bottom > y).then_some(Span {
            x: x..right,
            y: y..bottom,
        })
    }
}

// Premultiplied source-over uses a denominator of 256 for partial opacity.
pub(crate) fn over(src: u32, dst: u32) -> u32 {
    let opacity = src >> 24;
    match opacity {
        0 => dst,
        255 => src,
        _ => {
            let mut result = 0;
            for shift in [0, 8, 16, 24] {
                let background = ((dst >> shift) & 255) * (255 - opacity);
                let sum = ((src >> shift) & 255) + (background >> 8);
                result |= sum.min(255) << shift;
            }
            result
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Sample {
    pub first: usize,
    pub second: usize,
    pub fraction: u32,
}

impl Sample {
    pub fn new(center: u64, limit: usize) -> Self {
        let fixed = center.saturating_sub(32768);
        let first = (fixed >> 16) as usize;
        let last = limit.wrapping_sub(1);
        if first >= limit {
            return Self {
                first: last,
                second: last,
                fraction: 0,
            };
        }
        // Keep the fractional weight even if both taps use the edge texel.
        Self {
            first,
            second: (first + 1).min(last),
            fraction: (fixed >> 8) as u32 & 255,
        }
    }
}

pub(crate) struct Scale {
    pub direct: bool,
    width: usize,
    height: usize,
    dx: u64,
    dy: u64,
}

fn center(index: usize, step: u64) -> u64 {
    (index as u64).wrapping_mul(step).wrapping_add(step / 2)
}

impl Scale {
    pub fn new(src: Bitmap, width: usize, height: usize) -> Option<Self> {
        if src.width == 0 || src.height == 0 {
            return None;
        }
        Some(Self {
            direct: src.width == width && src.height == height,
            width: src.width,
            height: src.height,
            dx: ((src.width as u64) << 16).checked_div(width as u64)?,
            dy: ((src.height as u64) << 16).checked_div(height as u64)?,
        })
    }

    pub fn row(&self, y: usize) -> Sample {
        Sample::new(center(y, self.dy), self.height)
    }

    pub fn color(&self, x: usize, row: Sample, read: impl Fn(usize, usize) -> u32) -> u32 {
        if self.direct {
            return read(x, row.first);
        }
        let col = Sample::new(center(x, self.dx), self.width);
        bilerp(
            [
                read(col.first, row.first),
                read(col.second, row.first),
                read(col.first, row.second),
                read(col.second, row.second),
            ],
            col.fraction,
            row.fraction,
        )
    }
}
