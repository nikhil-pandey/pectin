//! Input bindings for the offline dispatch comparison.
use super::{Surface, TextureBinding};

impl TextureBinding {
    pub(crate) fn compute_input(surface: *const Surface, i: u8) -> Self {
        Self {
            surface,
            sampler_explicit: i >= 4,
            linear_filter: i & 1 != 0,
            clamp_to_edge: i & 2 != 0,
            min_linear: i & 1,
            mag_linear: i & 2,
            wrap_s: i % 4,
            wrap_t: (i + 1) % 4,
            border: i % 3,
            swizzle_explicit: i & 2 != 0,
            swizzle: [5, 3, 4, 2],
            min_lod: 128 + u16::from(i),
            max_lod: 3584 - u16::from(i),
            max_aniso: i.wrapping_sub(4),
            mip_filter: i % 3,
        }
    }
}
