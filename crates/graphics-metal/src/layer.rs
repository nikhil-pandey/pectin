//! WindowServer desktop layers from graphics/metal/layer.h at d5eb7eab.
#![forbid(unsafe_code)]

use crate::math_ffi::affine;

#[cfg_attr(test, derive(Clone, Copy, Debug, PartialEq))]
#[repr(C)]
pub(crate) struct Layer {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

#[cfg_attr(test, derive(Clone, Copy))]
#[repr(C)]
pub(crate) struct Source {
    pub width: usize,
    pub height: usize,
    pub format: usize,
    pub x: usize,
    pub y: usize,
    pub positioned: bool,
    pub offscreen: bool,
    pub constrained: bool,
}

impl Source {
    pub fn place(self, width: usize, height: usize, view: Layer) -> Layer {
        if self.width == 0 || self.height == 0 || (self.width >= width && self.height >= height) {
            return view;
        }
        let mut out = Layer {
            x: view.x,
            y: view.y,
            width: self.width.min(width),
            height: self.height.min(height),
        };
        let full = self.width == width;
        if full && (20..=48).contains(&self.height) && (!self.positioned || self.y == 0) {
            out.x = 0;
            out.y = 0;
        } else if self.positioned {
            out.x = self.x;
            // Only menu glyphs use top-down positions.
            let menu = !self.offscreen
                && self.y <= 14
                && out.height <= 32
                && out.width <= 200
                && (self.format == 1 || (self.width <= 48 && self.height <= 32));
            out.y = if menu {
                self.y
            } else {
                height.saturating_sub(self.y.wrapping_add(out.height))
            };
        } else if full && self.height < height {
            out.x = 0;
            out.y = 0;
        } else if !self.constrained {
            out.x = (width - out.width) / 2;
            out.y = (height - out.height) / 2;
        }
        out
    }
}

pub(crate) fn color(read: impl Fn(usize) -> Option<[f32; 4]>) -> Option<u32> {
    for index in 0..4 {
        let rgba = read(index * 16)?;
        let [r, g, b, a] = rgba;
        if !(a >= 0.05 && r + g + b > 0.02 && rgba.iter().all(|v| (0.0..=1.01).contains(v))) {
            continue;
        }
        // A unit vector is usually a transform row.
        let full = rgba[..3].iter().filter(|&&v| v > 0.98).count();
        let dark = rgba[..3].iter().filter(|&&v| v < 0.02).count();
        if full == 1 && dark == 2 {
            continue;
        }
        return Some(u32::from_le_bytes(
            [b, g, r, a].map(|v| (v.min(1.0) * 255.0) as u8),
        ));
    }
    None
}

#[repr(C)]
pub(crate) struct Point {
    pub x: f32,
    pub y: f32,
}

pub(crate) fn origin([x, y, z, w]: [f32; 4]) -> Option<Point> {
    ((-64.0..=2048.0).contains(&x)
        && (-64.0..=1200.0).contains(&y)
        && (-4.0..=4.0).contains(&z)
        && (w - 1.0).abs() < 0.05)
        .then_some(Point { x, y })
}

struct Range {
    low: f32,
    high: f32,
}

impl Range {
    fn axis(values: [f32; 4]) -> Option<Self> {
        let mut low = values[0];
        let mut high = low;
        for value in values {
            if !(-16384.0..=16384.0).contains(&value) {
                return None;
            }
            if value < low {
                low = value;
            }
            if value > high {
                high = value;
            }
        }
        // Each edge needs two vertices. Check the low edge first if the
        // tolerance intervals overlap. Clang contracts the tolerance on ARM64.
        let tolerance = affine(0.001, high - low, 0.02);
        let mut count = 0;
        for value in values {
            if value - low <= tolerance {
                count += 1;
            } else if high - value > tolerance {
                return None;
            }
        }
        (count == 2).then_some(Self { low, high })
    }

    fn pixels(&self, limit: usize) -> bool {
        self.low >= -2.0 && self.high <= limit as f32 + 2.0 && self.high - self.low >= 4.0
    }

    fn normalized(&self) -> bool {
        self.low >= -1.05 && self.high <= 1.05 && self.high - self.low >= 0.01
    }

    fn clip(self, limit: usize, minimum: i32) -> Option<(usize, usize)> {
        let start = (self.low as i32).max(0);
        let end = if self.high > limit as f32 {
            limit as i32
        } else {
            self.high as i32
        };
        let length = end - start;
        (length >= minimum).then_some((start as usize, length as usize))
    }
}

fn rectangle(points: [[f32; 2]; 4], width: usize, height: usize) -> Option<Layer> {
    let mut x = Range::axis(points.map(|p| p[0]))?;
    let mut y = Range::axis(points.map(|p| p[1]))?;
    let pixels = x.pixels(width) && y.pixels(height);
    if !pixels {
        // Positive unit coordinates alone could be UVs.
        if (x.low >= -0.01 && y.low >= -0.01) || !x.normalized() || !y.normalized() {
            return None;
        }
        x = Range {
            low: affine(0.5, x.low, 0.5) * width as f32,
            high: affine(0.5, x.high, 0.5) * width as f32,
        };
        y = Range {
            low: affine(0.5, y.high, -0.5) * height as f32,
            high: affine(0.5, y.low, -0.5) * height as f32,
        };
    }
    let minimum = if pixels { 1 } else { 4 };
    let (x, width) = x.clip(width, minimum)?;
    let (y, height) = y.clip(height, minimum)?;
    Some(Layer {
        x,
        y,
        width,
        height,
    })
}

pub(crate) fn quad(
    bytes: usize,
    width: usize,
    height: usize,
    read: impl Fn(usize) -> Option<[f32; 2]>,
) -> Option<Layer> {
    const LIMIT: usize = 0x07ff_ffff;
    if width == 0 || height == 0 || width > LIMIT || height > LIMIT {
        return None;
    }
    for stride in [16, 8, 24, 32] {
        if bytes < 4 * stride {
            continue;
        }
        let mut points = [[0.0; 2]; 4];
        for (index, point) in points.iter_mut().enumerate() {
            *point = read(index * stride)?;
        }
        if let Some(layer) = rectangle(points, width, height) {
            return Some(layer);
        }
    }
    None
}
