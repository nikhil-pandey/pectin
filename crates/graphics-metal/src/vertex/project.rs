//! WindowServer vertex projection and point/line expansion from
//! graphics/metal/device.m::_rvDraw at 288b9aa.
#![forbid(unsafe_code)]

use super::Pulled;
use crate::math_ffi::{affine, affine64, finite};
use crate::sampling::Vertex;
use core::mem::MaybeUninit;

#[repr(C)]
pub(crate) struct Transform {
    pub matrix: [f32; 16],
    pub texture: [f32; 8],
    pub viewport: [f64; 4],
}

pub(crate) fn usable(matrix: &[f32; 16]) -> bool {
    matrix.iter().copied().all(finite) && matrix.iter().filter(|&&x| x != 0.0).count() >= 2
}

impl Transform {
    pub(crate) fn configure(
        &mut self,
        [first, second]: [bool; 2],
        available: usize,
        read: impl FnOnce(usize) -> [f32; 8],
        extent: [usize; 2],
    ) {
        let [_, _, width, height] = self.viewport;
        if !(width > 0.5 && height > 0.5) {
            self.viewport = [0.0, 0.0, extent[0] as f64, extent[1] as f64];
        }
        self.texture = [1., 1., 0., 0., 1., 1., 0., 0.];
        // Generic shaders pack just the requested transforms. A specialized
        // shader supplies one or two contiguous transforms.
        let count = match (first, second) {
            (true, true) => 8,
            (false, false) if available >= 32 => 8,
            _ => 4,
        };
        if available < count * 4 {
            return;
        }
        let values = read(count);
        if values[..count].iter().copied().all(finite) {
            let offset = if second && !first { 4 } else { 0 };
            self.texture[offset..offset + count].copy_from_slice(&values[..count]);
        }
    }

    fn clip(&self, row: usize, [x, y, z, w]: [f32; 4]) -> f32 {
        // Clang rounds the y product first, then contracts x, z and w
        // successively on ARM64. No reassociation across the four terms.
        let m = &self.matrix;
        let xy = affine(m[row + 4] * y, m[row], x);
        let xyz = affine(xy, m[row + 8], z);
        affine(xyz, m[row + 12], w)
    }

    pub(crate) fn project(&self, input: Pulled, tint: bool, maximum: &mut f32) -> Option<Vertex> {
        if !input.valid {
            return None;
        }
        let x = self.clip(0, input.position);
        let y = self.clip(1, input.position);
        let w = self.clip(3, input.position);
        if !(w > 1e-6 && finite(x) && finite(y)) {
            return None;
        }
        let [left, top, width, height] = self.viewport;
        let mut uv = [input.texture0, input.texture1];
        for (pair, tm) in uv.iter_mut().zip(self.texture.as_chunks::<4>().0) {
            pair[0] = affine(tm[2], pair[0], tm[0]);
            pair[1] = affine(tm[3], pair[1], tm[1]);
            if !finite(pair[0]) || !finite(pair[1]) {
                *pair = [0.; 2];
            }
        }
        for value in uv[0] {
            if value.abs() > *maximum {
                *maximum = value.abs();
            }
        }
        let color = if tint { [0.22; 4] } else { input.color };
        Some(Vertex {
            // The perspective divide is single precision. Only the viewport
            // conversion widens to the doubles in MTLViewport.
            x: affine64(left, (f64::from(x / w) + 1.) * 0.5, width) as f32,
            y: affine64(top, (1. - f64::from(y / w)) * 0.5, height) as f32,
            uv,
            color: color.map(MaybeUninit::new),
        })
    }
}

pub(crate) fn primitives(primitive: usize, count: usize) -> usize {
    match primitive {
        0 => count,
        1 => count / 2,
        2 => count.saturating_sub(1),
        _ => 0,
    }
}

fn point(v: Vertex, radius: f32) -> Option<[Vertex; 4]> {
    if !finite(radius) || radius <= 0.0 {
        return None;
    }
    Some([
        Vertex {
            x: v.x - radius,
            y: v.y - radius,
            ..v
        },
        Vertex {
            x: v.x + radius,
            y: v.y - radius,
            ..v
        },
        Vertex {
            x: v.x + radius,
            y: v.y + radius,
            ..v
        },
        Vertex {
            x: v.x - radius,
            y: v.y + radius,
            ..v
        },
    ])
}

fn line(a: Vertex, b: Vertex) -> Option<[Vertex; 4]> {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    if dx == 0.0 && dy == 0.0 {
        return None;
    }
    // The diamond-exit rule includes the first pixel and excludes the
    // last. Shift away from pixel centers along the dominant axis.
    let horizontal = dx.abs() >= dy.abs();
    let delta = if horizontal { dx } else { dy };
    let epsilon = if delta < 0.0 {
        1.0 / 1024.0
    } else {
        -1.0 / 1024.0
    };
    let mut quad = [a, b, b, a];
    for (i, v) in quad.iter_mut().enumerate() {
        let width = if i < 2 { -0.5 } else { 0.5 };
        if horizontal {
            v.x += epsilon;
            v.y += width;
        } else {
            v.y += epsilon;
            v.x += width;
        }
    }
    Some(quad)
}

pub(crate) fn expand(
    primitive: usize,
    count: usize,
    vertex: impl Fn(usize) -> Option<Vertex>,
    diameter: impl Fn(usize) -> f32,
    out: &mut [MaybeUninit<[Vertex; 6]>],
) -> usize {
    let mut emitted = 0;
    for p in 0..primitives(primitive, count) {
        let index = if primitive == 1 { 2 * p } else { p };
        let Some(a) = vertex(index) else { continue };
        let quad = if primitive == 0 {
            point(a, 0.5 * diameter(index))
        } else {
            let Some(b) = vertex(index + 1) else { continue };
            line(a, b)
        };
        if let Some([a, b, c, d]) = quad {
            out[emitted].write([a, b, c, a, c, d]);
            emitted += 1;
        }
    }
    emitted * 6
}
