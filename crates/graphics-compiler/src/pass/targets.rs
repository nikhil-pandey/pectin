//! Attachments shared by successive V3D jobs in one Metal render pass.

use super::{Formats, Native, Pass, Target, V3d};
use crate::resources::split_aspects;
use core::mem::offset_of;
pub(crate) use pectin_graphics_layout::transfer::Surface;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Color {
    surface: Surface,
    load: u32,
    store: bool,
    clear: [f64; 4],
    resolve: Surface,
    layer_stride: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Aspect {
    surface: Surface,
    layer_stride: u32,
    load: bool,
    store: bool,
}

const _: () = {
    assert!(size_of::<Surface>() == 40 && align_of::<Surface>() == 8);
    assert!(offset_of!(Surface, bo) == 0 && offset_of!(Surface, offset) == 8);
    assert!(size_of::<Color>() == 128 && align_of::<Color>() == 8);
    assert!(offset_of!(Color, surface) == 0 && offset_of!(Color, load) == 40);
    assert!(offset_of!(Color, store) == 44 && offset_of!(Color, clear) == 48);
    assert!(offset_of!(Color, resolve) == 80 && offset_of!(Color, layer_stride) == 120);
    assert!(size_of::<Aspect>() == 48 && align_of::<Aspect>() == 8);
    assert!(offset_of!(Aspect, surface) == 0 && offset_of!(Aspect, layer_stride) == 40);
    assert!(offset_of!(Aspect, load) == 44 && offset_of!(Aspect, store) == 45);
};

impl Color {
    pub(crate) fn buffer(&self) -> *mut pectin_graphics_layout::transfer::Buffer {
        self.surface.bo
    }

    pub(crate) fn stored(&self) -> bool {
        !self.surface.bo.is_null() && self.store
    }
    pub(crate) fn resolves(&self) -> bool {
        !self.resolve.bo.is_null()
    }
}

// The first job keeps the encoder's load actions. On continuation only
// change the job-local copy, leaving holes and final store actions alone.
pub(crate) fn load_colors(colors: &mut [Color; 8], count: u32, jobs: u32) {
    if jobs != 0 {
        for color in colors.iter_mut().take(count as usize) {
            if !color.surface.bo.is_null() {
                color.load = 1; // MF_LOAD_LOAD
            }
        }
    }
}

// Intermediate jobs store the samples. Only the last job resolves them.
pub(crate) fn preserve_colors(colors: &mut [Color; 8], count: u32) {
    for color in colors.iter_mut().take(count as usize) {
        if !color.surface.bo.is_null() {
            color.store = true;
        }
        color.resolve = Surface::default();
    }
}

impl Pass {
    pub(crate) fn preserve_aspects(
        &self,
        next: &mut [Aspect; 2],
        intermediate: &mut [Aspect; 2],
        mut allocate: impl FnMut(u32, &Target, &mut Surface) -> bool,
    ) -> bool {
        let aspects = split_aspects(
            self.has_depth,
            self.has_stencil,
            self.zs_format == Native::D24S8 as u8,
        );
        for (index, aspect) in next.iter_mut().enumerate() {
            if aspects & (1 << index) == 0 {
                continue;
            }
            if aspect.surface.bo.is_null() {
                let format = if index == 0 {
                    self.zs_format
                } else {
                    Native::S8 as u8
                };
                let scratch =
                    V3d.scratch(self.width, self.height, self.samples, self.layers, format);
                if scratch.bytes == 0 || !allocate(index as u32, &scratch, &mut aspect.surface) {
                    return false;
                }
                aspect.layer_stride = scratch.layer_stride;
            }
            // Copy the current load before arming the next job. The pass
            // keeps its original store even for a transient aspect.
            intermediate[index] = *aspect;
            intermediate[index].store = true;
            aspect.load = true;
        }
        true
    }
}

impl Target {
    pub(crate) fn surface(
        &self,
        bo: *mut pectin_graphics_layout::transfer::Buffer,
        tiled: bool,
    ) -> Surface {
        use pectin_graphics_layout::transfer::{raster_surface, uif_surface};
        let format = u32::from(self.format);
        if tiled {
            uif_surface(bo, self.offset, self.width, self.height, format)
        } else {
            raster_surface(bo, self.offset, self.width, self.height, self.pitch, format)
        }
    }

    pub(crate) fn color_target(&self, surface: Surface, attachment: &super::Attachment) -> Color {
        Color {
            surface,
            load: self.load.into(),
            store: self.store,
            clear: attachment.clear,
            layer_stride: self.layer_stride,
            resolve: Surface::default(),
        }
    }

    pub(crate) fn resolve_target(&self, color: &mut Color, surface: Surface) {
        if self.store {
            color.resolve = surface;
        }
    }

    pub(crate) fn aspect(&self, surface: Surface) -> Aspect {
        Aspect {
            surface,
            layer_stride: self.layer_stride,
            load: self.load != 0,
            store: self.store,
        }
    }
}
