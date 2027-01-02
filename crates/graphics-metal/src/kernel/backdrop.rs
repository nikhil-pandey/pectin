//! The measured quarter-weight capture from graphics/compositor/hdr_backdrop_match.h at 0b0f89f6.

use super::{HDR, Plan, Surfaces, Textures, Vertices, copy, finite};
use crate::math_ffi::affine64;

pub(crate) fn eligible(textures: &Textures) -> bool {
    let [gx, gy, gz] = textures.grid;
    textures.source_pixel == 115
        && textures.target_pixel == 115
        && textures.group == [32, 32, 1]
        && gz == 1
        && (1..=256).contains(&gx)
        && (1..=256).contains(&gy)
        && textures
            .target_size
            .into_iter()
            .all(|n| (1..=8192).contains(&n))
}

pub(crate) fn taps(mode: u32, read: impl FnOnce() -> [u32; 12]) -> bool {
    const TAPS: [f32; 12] = [-1., 1., 1., 1., -1., -1., 1., -1., 0.25, 0.25, 0.25, 0.25];
    mode == 1 && read() == TAPS.map(f32::to_bits)
}

pub(crate) struct Backdrop {
    pub offset: [i32; 2],
    pub count: u32,
    pub zero: u32,
    pub transform: [f32; 4],
    pub bounds: [u32; 4],
    pub interior: [u32; 4],
    pub edge: u32,
}

impl Backdrop {
    pub(crate) fn plan(self, surfaces: Surfaces, textures: &Textures) -> Option<(Plan, Vertices)> {
        if self.count != 1 || self.zero > 1 || self.edge != 0 || self.bounds != self.interior {
            return None;
        }
        let size = textures.target_size.map(|n| n as i32);
        let mut clip = [0; 4];
        let mut origin = [0.0f32; 2];
        let mut clamp = [0.0; 4];
        for (axis, step) in [4.0, -4.0].into_iter().enumerate() {
            let start = self.offset[axis];
            let low = self.bounds[axis];
            let high = self.bounds[axis + 2];
            if start < 0 || start >= size[axis] || low >= high || high > size[axis] as u32 {
                return None;
            }
            let end = (start + textures.grid[axis] as i32 * 32).min(size[axis]);
            let lo = start.max(low as i32);
            let hi = end.min(high as i32);
            if lo >= hi {
                return None;
            }
            clip[axis] = if self.zero != 0 { start } else { lo };
            clip[axis + 2] = if self.zero != 0 { end } else { hi };
            clamp[axis] = lo as f32;
            clamp[axis + 2] = hi as f32;

            let base = self.transform[axis];
            let stride = self.transform[axis + 2];
            if !finite(base) || !finite(stride) || base.abs() > 32768.0 {
                return None;
            }
            // floor(base + .5) for a bounded finite value, including negative
            // half-texel ties. Check both ends of the sampled interval.
            let rounded = f64::from(base) + 0.5;
            let trunc = rounded as i32;
            let nearest = trunc - i32::from(f64::from(trunc) > rounded);
            let delta = f64::from(base) - f64::from(nearest);
            for position in [lo, hi - 1] {
                if affine64(delta, f64::from(stride) - step, f64::from(position)).abs()
                    > 1.0 / 4096.0
                {
                    return None;
                }
            }
            origin[axis] = nearest as f32;
        }
        let xy = clip.map(|n| n as f32);
        let second = xy.map(|n| n - 0.5);
        // Halves, integer origins and steps of ±4 are all exact here.
        let uv = core::array::from_fn(|i| origin[i % 2] + [4.0, -4.0][i % 2] * second[i]);
        let plan = Plan {
            operation: HDR,
            draw: surfaces.draw(clip, clamp, self.zero as i32, 0, 6),
            needs_clean: self.zero == 0 || clip != [0, 0, size[0], size[1]],
            ..Plan::default()
        };
        Some((plan, copy::vertices(xy, uv, second)))
    }
}
