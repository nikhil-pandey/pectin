//! Attachments shared by successive V3D jobs in one Metal render pass.

use super::{Formats, Native, Pass, Target, V3d};
use crate::resources::{invalidate_aspects, split_aspects};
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
    pub(crate) fn surface(&self) -> &Surface {
        &self.surface
    }

    pub(crate) fn loaded(&self) -> bool {
        self.load == 1 // MF_LOAD_LOAD
    }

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

impl Aspect {
    #[cfg(native_depth_stencil)]
    pub(crate) fn fields(self) -> (Surface, u32, bool, bool) {
        (self.surface, self.layer_stride, self.load, self.store)
    }

    pub(crate) fn invalidations(
        pair: &[Self; 2],
        scratch: &[*mut core::ffi::c_void; 2],
    ) -> [Option<*mut pectin_graphics_layout::transfer::Buffer>; 2] {
        let mask = |[depth, stencil]: [bool; 2]| u8::from(depth) | (u8::from(stencil) << 1);
        let stores = mask(pair.map(|target| target.store));
        let temporary = mask(scratch.map(|bo| !bo.is_null()));
        let buffers = pair.map(|target| target.surface.bo);
        let invalidate = invalidate_aspects(stores, temporary, buffers[0] == buffers[1]);
        core::array::from_fn(|index| (invalidate & (1 << index) != 0).then_some(buffers[index]))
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

// A late action changes both the pass used on restart and the current
// job, which does not emit its stores until the end of the job.
pub(crate) fn set_aspect_store(
    pass: &mut [Aspect; 2],
    job: &mut [Aspect; 2],
    scratch: &[*mut core::ffi::c_void; 2],
    stencil: u8,
    store: bool,
) -> bool {
    let index = usize::from(stencil);
    let Some(aspect) = pass.get_mut(index) else {
        return false;
    };
    let bound = store && !aspect.surface.bo.is_null();
    if !super::aspect_store(store, bound, bound && !scratch[index].is_null()) {
        return false;
    }
    job[index].store = store;
    aspect.store = store;
    true
}

pub(crate) fn set_color_store<'a>(
    pass: &mut [Color],
    resolves: &[Surface],
    index: u32,
    store: bool,
    resolve: bool,
    lock_job: impl FnOnce() -> &'a mut [Color],
) -> super::Diagnostic {
    let slot = index as usize;
    let color = pass.get_mut(slot);
    let bound = color
        .as_ref()
        .is_some_and(|color| !color.surface.bo.is_null());
    let status = super::color_store(
        index,
        bound,
        resolve,
        bound && resolve && !resolves[slot].bo.is_null(),
    );
    if let Some(color) = color
        && status.text[0] == 0
    {
        let job = lock_job();
        color.store = store;
        color.resolve = if resolve {
            resolves[slot]
        } else {
            Surface::default()
        };
        // V3D can trim unused trailing targets. A resolve BO joins the job
        // when the store packet is emitted, never when the action changes.
        if let Some(active) = job.get_mut(slot) {
            active.store = store;
            active.resolve = color.resolve;
        }
    }
    status
}
