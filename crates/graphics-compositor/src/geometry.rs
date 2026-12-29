//! Texture footprints and tile coverage for WindowServer draws.
#![forbid(unsafe_code)]

use crate::geometry_ffi::{ceilf, floorf};

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct Rect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Rect>() == 16 && align_of::<Rect>() == 4);
    assert!(offset_of!(Rect, x0) == 0 && offset_of!(Rect, y0) == 4);
    assert!(offset_of!(Rect, x1) == 8 && offset_of!(Rect, y1) == 12);
};

pub type Point = [f32; 2];

#[derive(Clone, Copy)]
struct Bounds {
    low: Point,
    high: Point,
}

impl Bounds {
    fn include(&mut self, point: Point) {
        for (i, value) in point.into_iter().enumerate() {
            self.low[i] = self.low[i].min(value);
            self.high[i] = self.high[i].max(value);
        }
    }

    fn corner(self, point: Point) -> Option<u8> {
        let mut corner = 0;
        for (i, value) in point.into_iter().enumerate() {
            if value == self.high[i] {
                corner |= 1 << i;
            } else if value != self.low[i] {
                return None;
            }
        }
        Some(corner)
    }

    fn missing(self, vertices: [Point; 3]) -> Option<u8> {
        let [a, b, c] = vertices.map(|p| self.corner(p));
        let (a, b, c) = (a?, b?, c?);
        if a == b || b == c || a == c || self.low[0] >= self.high[0] || self.low[1] >= self.high[1]
        {
            return None;
        }
        Some(6 - a - b - c)
    }

    fn bits(self) -> [[u32; 2]; 2] {
        [self.low, self.high].map(|pair| pair.map(f32::to_bits))
    }

    fn clipped(self, clip: Rect, margin: f32) -> Option<Rect> {
        let start = |x: f32| ceilf(x - 0.5 - margin) as i32;
        let end = |x: f32| floorf(x - 0.5 + margin) as i32 + 1;
        let r = Rect {
            x0: start(self.low[0]).max(clip.x0),
            y0: start(self.low[1]).max(clip.y0),
            x1: end(self.high[0]).min(clip.x1),
            y1: end(self.high[1]).min(clip.y1),
        };
        (r.x0 < r.x1 && r.y0 < r.y1).then_some(r)
    }
}

// Pixel centers are at i + 0.5. Expand touched bounds and shrink fully
// covered bounds by 1/16 pixel, above the rasterizer's 1/256 pixel grid.
const MARGIN: f32 = 0.0625;
pub const MAX_TRIANGLES: usize = 512;

pub fn cover(
    triangles: impl Iterator<Item = Option<[Point; 3]>>,
    opaque: bool,
    clip: Rect,
    touch: &mut [Rect; MAX_TRIANGLES],
    full: &mut [Rect; MAX_TRIANGLES / 2],
) -> Option<(usize, usize)> {
    let mut previous = None;
    let (mut nt, mut nf) = (0, 0);
    for triangle in triangles {
        let Some(vertices) = triangle else {
            previous = None;
            continue;
        };
        let mut bounds = Bounds {
            low: vertices[0],
            high: vertices[0],
        };
        for point in vertices {
            if !point.iter().all(|x| x.abs() < 1e6) {
                return None;
            }
            bounds.include(point);
        }
        if let Some(r) = bounds.clipped(clip, MARGIN) {
            touch[nt] = r;
            nt += 1;
        }
        if !opaque {
            continue;
        }
        let Some(missing) = bounds.missing(vertices) else {
            previous = None;
            continue;
        };
        // Only adjacent triangles with identical boxes and opposite
        // missing corners can replace a load with a full overwrite.
        if previous == Some((3 - missing, bounds.bits())) {
            if let Some(r) = bounds.clipped(clip, -MARGIN) {
                full[nf] = r;
                nf += 1;
            }
            previous = None;
        } else {
            previous = Some((missing, bounds.bits()));
        }
    }
    Some((nt, nf))
}

// A client-memory texture, a draw sampling another mip level or an empty
// draw cannot supply a single tracked read. Preserve the original positive
// comparison so a NaN mix still tracks the base level.
pub(crate) fn tracks_read(
    handle: u32,
    next_mix: impl FnOnce() -> f32,
    count: impl FnOnce() -> u32,
) -> bool {
    if handle == 0 || next_mix() > 0.0 {
        return false;
    }
    count() != 0
}

pub fn footprint(
    coordinates: impl Iterator<Item = Point>,
    offsets: &[Point],
    size: [u32; 2],
    normalized: bool,
    // The blur path uses the same contraction settings as the native draw code.
    blur_scale: Option<extern "C" fn(f32, f32, f32) -> f32>,
) -> Option<Rect> {
    let mut bounds = Bounds {
        low: [f32::INFINITY; 2],
        high: [f32::NEG_INFINITY; 2],
    };
    for uv in coordinates {
        if !uv.iter().all(|v| v.is_finite()) {
            return None;
        }
        bounds.include(uv);
    }
    let mut radius = [0.0_f32; 2];
    for offset in offsets {
        for i in 0..2 {
            radius[i] = radius[i].max(offset[i].abs());
        }
    }
    let axis = |i: usize| {
        let extent = size[i] as f32;
        let scale = if normalized { extent } else { 1.0 };
        let low = bounds.low[i] - radius[i];
        let high = bounds.high[i] + radius[i];
        let (start, end) = match blur_scale {
            Some(pad) => (pad(low, scale, -1.0), ceilf(pad(high, scale, 1.0))),
            None => (floorf(low * scale) - 1.0, ceilf(high * scale) + 1.0),
        };
        (
            start.max(0.0).min(extent - 1.0) as i32,
            end.max(1.0).min(extent) as i32,
        )
    };
    let (mut x0, x1) = axis(0);
    let (y0, y1) = axis(1);
    if blur_scale.is_some() {
        x0 &= !7; // 64-byte alignment for the RGBA16F TFU source
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
    }
    Some(Rect { x0, y0, x1, y1 })
}

pub fn triangles(count: usize, strip: bool) -> impl Iterator<Item = [usize; 3]> {
    let n = if strip {
        count.saturating_sub(2)
    } else {
        count / 3
    };
    (0..n).map(move |i| {
        let start = if strip { i } else { i * 3 };
        [start, start + 1, start + 2]
    })
}

// Include every valid vertex, including vertices that were part of a
// rejected triangle. The native scissor adds a one-pixel halo.
pub fn scissor(mut clip: Rect, points: impl Iterator<Item = Point>) -> Option<Rect> {
    let mut bounds = Bounds {
        low: [1e30; 2],
        high: [-1e30; 2],
    };
    for point in points {
        bounds.include(point);
    }
    let [x0, y0] = bounds.low.map(|x| x - 1.0);
    let [x1, y1] = bounds.high.map(|x| x + 2.0);
    if x0 > clip.x0 as f32 {
        clip.x0 = x0 as i32;
    }
    if y0 > clip.y0 as f32 {
        clip.y0 = y0 as i32;
    }
    if x1 < clip.x1 as f32 {
        clip.x1 = x1 as i32;
    }
    if y1 < clip.y1 as f32 {
        clip.y1 = y1 as i32;
    }
    (clip.x0 < clip.x1 && clip.y0 < clip.y1).then_some(clip)
}

// The measured TFU path is for the sixteen bilinear taps of a symmetric
// four-tap kernel. The crop includes the halo and native tile alignment.
#[repr(C)]
pub struct BlurSource {
    pub(crate) taps: i32,
    pub(crate) symmetry: i32,
    pub(crate) dst_width: u32,
    pub(crate) dst_height: u32,
    pub(crate) handle: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pitch: u32,
    pub(crate) offset: u32,
    pub(crate) format: i32,
    pub(crate) clean: bool,
    pub(crate) normalized: bool,
    pub(crate) linear: bool,
}

impl BlurSource {
    pub fn eligible(&self, disabled: impl FnOnce() -> bool) -> bool {
        self.taps == 4
            && self.symmetry == 2
            && self.dst_width == 64
            && self.dst_height == 64
            && self.handle != 0
            && self.clean
            && self.normalized
            && self.linear
            && self.format == crate::compositor::RGBA16F_RAW
            && (self.pitch | self.offset) & 63 == 0
            && (1..=8192).contains(&self.width)
            && (1..=8192).contains(&self.height)
            && !disabled()
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub bytes: u32,
}

impl Crop {
    pub fn measure(&mut self, bounds: Rect, size: impl FnOnce(u32, u32) -> u32) -> bool {
        self.x = bounds.x0 as u32;
        self.y = bounds.y0 as u32;
        self.width = bounds.x1.wrapping_sub(bounds.x0) as u32;
        self.height = bounds.y1.wrapping_sub(bounds.y0) as u32;
        self.bytes = size(self.width, self.height);
        self.width <= 80 && self.height <= 80 && self.bytes != 0
    }
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<BlurSource>() == 44 && align_of::<BlurSource>() == 4);
    assert!(offset_of!(BlurSource, taps) == 0 && offset_of!(BlurSource, symmetry) == 4);
    assert!(offset_of!(BlurSource, dst_width) == 8 && offset_of!(BlurSource, dst_height) == 12);
    assert!(offset_of!(BlurSource, handle) == 16 && offset_of!(BlurSource, width) == 20);
    assert!(offset_of!(BlurSource, height) == 24 && offset_of!(BlurSource, pitch) == 28);
    assert!(offset_of!(BlurSource, offset) == 32 && offset_of!(BlurSource, format) == 36);
    assert!(offset_of!(BlurSource, clean) == 40 && offset_of!(BlurSource, normalized) == 41);
    assert!(offset_of!(BlurSource, linear) == 42);
    assert!(size_of::<Crop>() == 20 && align_of::<Crop>() == 4);
    assert!(offset_of!(Crop, x) == 0 && offset_of!(Crop, y) == 4);
    assert!(offset_of!(Crop, width) == 8 && offset_of!(Crop, height) == 12);
    assert!(offset_of!(Crop, bytes) == 16);
};
