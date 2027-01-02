//! Compact application triangles from graphics/metal/raster.h at 1082000a.
#![forbid(unsafe_code)]

use crate::math_ffi::affine;

#[cfg(test)]
mod tests;

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub rgba: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Lighting {
    pub mvp: [f32; 16],
    pub direction: [f32; 4],
}

impl Lighting {
    // The compact CPU path uses a different ambient term from the GPU mesh.
    pub const IDENTITY: Self = Self {
        mvp: [
            1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
        ],
        direction: [0., 1., 0., 0.35],
    };
}

#[derive(Clone, Copy)]
pub(crate) struct Projected {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub bgr: [f32; 3],
    pub alpha: f32,
}

// Clang rounds the middle product before contracting the first and third
// products in order on ARM64. Intel evaluates all three products separately.
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    let xy = affine(a[1] * b[1], a[0], b[0]);
    affine(xy, a[2], b[2])
}

impl Vertex {
    pub fn project(self, light: &Lighting, width: i32, height: i32) -> Option<Projected> {
        let m = &light.mvp;
        let clip = |row: usize| dot([m[row], m[row + 4], m[row + 8]], self.position) + m[row + 12];
        let w = clip(3);
        if w.is_nan() || w < 0.08 {
            return None;
        }
        let reciprocal = 1.0 / w;
        let [dx, dy, dz, ambient] = light.direction;
        let cosine = dot(self.normal, [dx, dy, dz]);
        let diffuse = affine(
            ambient,
            1.0 - ambient,
            if cosine < 0.0 { 0.0 } else { cosine },
        );
        let rim = if cosine > 0.65 {
            (cosine - 0.65) * 0.55
        } else {
            0.0
        };
        let [r, g, b, a] = self.rgba;
        Some(Projected {
            x: affine(0.5, clip(0) * reciprocal, 0.5) * width as f32,
            y: affine(0.5, clip(1) * -reciprocal, 0.5) * height as f32,
            z: clip(2) * reciprocal,
            bgr: [b, g, r].map(|color| affine(rim, color, diffuse).clamp(0.0, 1.0)),
            alpha: a.clamp(0.0, 1.0),
        })
    }
}

pub(crate) fn bgra(bgr: [f32; 3], alpha: f32) -> u32 {
    let [b, g, r] = bgr;
    u32::from_le_bytes([b, g, r, alpha].map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8))
}

fn flat_color([a, b, c]: &[Projected; 3]) -> Option<u32> {
    // Compare both reds, only the second green and only the third blue.
    // The first vertex supplies alpha for flat triangles.
    let difference = (a.bgr[2] - b.bgr[2]).abs()
        + (a.bgr[2] - c.bgr[2]).abs()
        + (a.bgr[1] - b.bgr[1]).abs()
        + (a.bgr[0] - c.bgr[0]).abs();
    (difference < 0.01).then(|| bgra(a.bgr, a.alpha))
}

fn shaded_color(points: &[Projected; 3], weights: [f32; 3]) -> u32 {
    let mut color = 0xff00_0000;
    for channel in 0..3 {
        let value = dot(weights, points.map(|p| p.bgr[channel]));
        color |= ((value * 255.0) as u32) << (8 * channel);
    }
    color
}

pub(crate) fn depth_bytes(width: usize, height: usize) -> Option<usize> {
    if width == 0 || height == 0 || width > i32::MAX as usize || height > i32::MAX as usize {
        return None;
    }
    width
        .checked_mul(height)?
        .checked_mul(size_of::<f32>())
        .filter(|&n| n <= isize::MAX as usize)
}

pub(crate) struct Canvas {
    pub width: usize,
    pub height: usize,
    pub pitch: usize, // color words per row
}

impl Canvas {
    pub fn fits(&self, color_bytes: usize, depth: usize) -> bool {
        let Some(bytes) = depth_bytes(self.width, self.height) else {
            return false;
        };
        if depth < bytes || self.pitch < self.width {
            return false;
        }
        let words = color_bytes.min(isize::MAX as usize) / size_of::<u32>();
        words >= self.width && (self.height - 1) <= (words - self.width) / self.pitch
    }

    pub fn triangle(
        &self,
        vertices: [Vertex; 3],
        lighting: &Lighting,
        cull: bool,
        depth: &mut [f32],
        mut write: impl FnMut(usize, u32),
    ) {
        let project =
            |vertex: Vertex| vertex.project(lighting, self.width as i32, self.height as i32);
        let [Some(a), Some(b), Some(c)] = vertices.map(project) else {
            return;
        };
        let area = affine((c.x - a.x) * -(b.y - a.y), b.x - a.x, c.y - a.y);
        if (cull && area >= 0.0) || area.is_nan() || area.abs() < 0.0001 {
            return;
        }
        let left = a.x.min(b.x).min(c.x);
        let right = a.x.max(b.x).max(c.x);
        let top = a.y.min(b.y).min(c.y);
        let bottom = a.y.max(b.y).max(c.y);
        if left >= self.width as f32 || top >= self.height as f32 || right < -1.0 || bottom < -1.0 {
            return;
        }
        let x0 = left as usize;
        let y0 = top as usize;
        let end = |last: f32, limit: usize| {
            if last >= limit as f32 {
                limit
            } else {
                ((last as i32) + 1) as usize
            }
        };
        let x1 = end(right, self.width);
        let y1 = end(bottom, self.height);
        let p = [a, b, c];
        let flat = flat_color(&p);
        let scale = 1.0 / area;
        let dx = [b.y - c.y, c.y - a.y, a.y - b.y];
        let dy = [c.x - b.x, a.x - c.x, b.x - a.x];
        let step = dx.map(|d| d * scale);
        let anchors = [b, c, a];
        let z = p.map(|point| point.z);
        for y in y0..y1 {
            let mut weights: [f32; 3] = core::array::from_fn(|k| {
                let x = x0 as f32 + 0.5 - anchors[k].x;
                let y = y as f32 + 0.5 - anchors[k].y;
                affine(y * dy[k], x, dx[k]) * scale
            });
            for x in x0..x1 {
                if weights.iter().all(|&w| w >= 0.0) {
                    let next = dot(weights, z);
                    let previous = &mut depth[y * self.width + x];
                    if next < *previous {
                        *previous = next;
                        let color = flat.unwrap_or_else(|| shaded_color(&p, weights));
                        write(y * self.pitch + x, color);
                    }
                }
                for k in 0..3 {
                    weights[k] += step[k];
                }
            }
        }
    }
}
