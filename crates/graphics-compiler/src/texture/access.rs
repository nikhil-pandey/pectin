//! Compute texture bindings, base-level copies and raster reads.
#![forbid(unsafe_code)]

#[cfg(native_texture_test)]
pub(crate) mod workload;

use core::mem::offset_of;

pub const SLOTS: usize = 16;
pub(crate) const MAX_LEVELS: usize = 15;

pub(crate) const TEX_3D: u8 = 4;
pub(crate) const TEX_2D_MS: u8 = 6;

#[repr(C)]
#[derive(Clone, Copy)]
#[cfg_attr(
    any(
        test,
        native_pipeline_test,
        native_depth_stencil,
        native_mfcs_test,
        native_mip_cache,
        native_texture_test
    ),
    derive(Default)
)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct Texture {
    pub(crate) handle: u32,
    pub(crate) va: u32,
    pub(crate) offset: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pitch: u32,
    pub(crate) pixel_format: u32,
    pub(crate) swizzle: u32,
    pub(crate) kind: u8,
    pub(crate) layers: u32,
    pub(crate) levels: u32,
    pub(crate) level_offset: [u32; MAX_LEVELS],
    pub(crate) level_pitch: [u32; MAX_LEVELS],
    pub(crate) generation: u64,
    pub(crate) gpu_clean: u8,
    pub(crate) no_post_sync: u8,
    pub(crate) owned_bo: u8,
    pub(crate) surface_id: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
#[cfg_attr(native_texture_test, derive(Default))]
#[cfg_attr(native_variant_test, derive(PartialEq))]
pub(crate) struct Fetches {
    base: u32,
    other: u32,
}

#[repr(C)]
pub(crate) struct View {
    handle: u32,
    width: u32,
    height: u32,
    kind: u32,
    layers: u32,
    levels: u32,
}

impl Fetches {
    // A dynamic or sampled use prevents a base-only copy for the entire
    // compiled variant, independent of instruction order.
    pub(crate) fn record(mut self, slot: u32, constant_zero: bool) -> Self {
        if constant_zero {
            self.base |= 1 << slot;
        } else {
            self.other |= 1 << slot;
        }
        self
    }

    pub(crate) fn base_copy(
        &self,
        slot: u32,
        view: View,
        textures: &[u32; SLOTS],
        buffers: &[u32; 31],
    ) -> bool {
        let bit = 1 << slot;
        // A shared handle may need a full copy through another active view.
        self.base & !self.other & bit != 0
            && view.kind == 0
            && view.layers <= 1
            && (2..=15).contains(&view.levels)
            && view.handle != 0
            && !textures
                .iter()
                .enumerate()
                .any(|(i, &h)| i != slot as usize && h == view.handle)
            && !buffers.contains(&view.handle)
    }
}

impl From<&Texture> for View {
    fn from(texture: &Texture) -> Self {
        Self {
            handle: texture.handle,
            width: texture.width,
            height: texture.height,
            kind: texture.kind.into(),
            layers: texture.layers,
            levels: texture.levels,
        }
    }
}

impl View {
    // Estimate when a tiled copy for a single-level image would cost more
    // than the work itself. The divisor allows for repeated four-tap reads.
    pub(crate) fn raster(
        self,
        groups: &[u32; 3],
        local: &[u32; 3],
        threads: Option<&[u32; 3]>,
    ) -> bool {
        let pixels = u64::from(self.width) * u64::from(self.height);
        if self.kind != 0 || self.layers > 1 || self.levels > 1 || pixels < 1 << 20 {
            return false;
        }
        let [x, y, z] = match threads {
            Some(grid) => grid.map(u64::from),
            None => core::array::from_fn(|i| u64::from(groups[i]) * u64::from(local[i])),
        };
        z == 1 && x != 0 && y != 0 && x <= pixels / 16 / y
    }
}

const _: () = {
    assert!(size_of::<Fetches>() == 8 && align_of::<Fetches>() == 4);
    assert!(offset_of!(Fetches, base) == 0 && offset_of!(Fetches, other) == 4);
    assert!(size_of::<View>() == 24 && align_of::<View>() == 4);
    assert!(offset_of!(View, handle) == 0 && offset_of!(View, width) == 4);
    assert!(offset_of!(View, height) == 8 && offset_of!(View, kind) == 12);
    assert!(offset_of!(View, layers) == 16 && offset_of!(View, levels) == 20);
};

// Native descriptors outside the masks may be uninitialized. Read only
// handles selected by the compiled texture and buffer usage masks.
pub(crate) fn selected_handles<const N: usize>(mask: u32, read: impl Fn(usize) -> u32) -> [u32; N] {
    core::array::from_fn(|i| if mask & (1 << i) != 0 { read(i) } else { 0 })
}

#[cfg(test)]
#[path = "access/tests.rs"]
mod tests;
