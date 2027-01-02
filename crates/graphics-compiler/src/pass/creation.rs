//! Ordered creation of a Metal render pass. Native code owns each resource
//! from the moment it is allocated and unwinds the partial pass on error.

use super::{Attachment, Diagnostic, Formats, MAX_LAYERS, Pass, Status, Target, error};
use core::mem::offset_of;

#[cfg(native_depth_stencil)]
pub(crate) mod depth_stencil;
#[cfg(native_mfcs_test)]
mod mfcs;
#[cfg(test)]
pub(super) mod parity;

#[repr(C)]
#[cfg_attr(any(test, native_depth_stencil), derive(Clone, Copy))]
#[cfg_attr(any(test, native_depth_stencil, native_mfcs_test), derive(Default))]
pub(crate) struct Descriptor {
    color: [Attachment; 8],
    depth: Attachment,
    stencil: Attachment,
    width: u32,
    height: u32,
    samples: u32,
    layers: u32,
}

const _: () = {
    assert!(size_of::<Descriptor>() == 976 && align_of::<Descriptor>() == 8);
    assert!(offset_of!(Descriptor, color) == 0 && offset_of!(Descriptor, depth) == 768);
    assert!(offset_of!(Descriptor, stencil) == 864 && offset_of!(Descriptor, width) == 960);
    assert!(offset_of!(Descriptor, height) == 964 && offset_of!(Descriptor, samples) == 968);
    assert!(offset_of!(Descriptor, layers) == 972);
};

#[repr(u8)]
#[derive(Clone, Copy)]
pub(crate) enum Surface {
    Color,
    Resolve,
    Depth,
    Stencil,
}

impl Descriptor {
    #[cfg(any(native_open_passes, native_pipeline_test, native_mfcs_test))]
    pub(crate) fn color_fixture(
        handle: u32,
        va: u32,
        pixel_format: u32,
        side: u32,
        pitch: u32,
        samples: u32,
    ) -> Self {
        let mut color = core::array::from_fn(|_| Attachment::default());
        color[0] = Attachment {
            pixel_format,
            handle,
            va,
            width: side,
            height: side,
            pitch,
            load: 2,
            store: 1,
            ..Attachment::default()
        };
        Self {
            color,
            depth: Attachment::default(),
            stencil: Attachment::default(),
            width: side,
            height: side,
            samples,
            layers: 0,
        }
    }

    #[cfg(native_mfcs_test)]
    pub(crate) fn load_color(&mut self, load: u8) {
        self.color[0].load = load;
    }

    #[cfg(native_mfcs_test)]
    pub(crate) fn depth_bounds_fixture(
        handle: u32,
        va: u32,
        width: u32,
        height: u32,
        pitch: u32,
    ) -> Self {
        let mut desc = Self::color_fixture(handle, va, 70, width, pitch, 0);
        desc.height = height;
        desc.color[0].height = height;
        desc.color[0].clear[3] = 1.;
        desc.depth.pixel_format = 252;
        desc.depth.load = 2;
        desc.depth.clear[0] = 0.5;
        desc
    }

    #[cfg(native_split_pass)]
    pub(crate) fn split_fixture(handle: u32, va: u32, layered: bool) -> Self {
        if layered {
            let mut desc = Self::color_fixture(handle, va, 70, 64, 64 * 4, 0);
            desc.layers = 3;
            desc.color[0].layer_stride = 64 * 64 * 4;
            desc.depth.pixel_format = 252;
            desc.depth.load = 2;
            desc.depth.clear[0] = 1.;
            desc
        } else {
            let mut desc = Self::color_fixture(handle, va, 115, 64, 64 * 8, 0);
            desc.stencil.pixel_format = 253;
            desc.stencil.load = 2;
            desc
        }
    }

    #[cfg(native_shared_jobs)]
    pub(crate) fn shared_fixture(handle: u32, va: u32, width: u32, height: u32) -> Self {
        let mut desc = Self::color_fixture(handle, va, 80, width, width * 4, 0);
        desc.height = height;
        let color = &mut desc.color[0];
        color.height = height;
        color.load = 1;
        color.gpu_clean = 1;
        color.no_post_sync = 1;
        desc
    }

    pub(crate) fn begin<T>(
        &self,
        formats: &impl Formats,
        allocate: impl FnOnce(&Pass) -> Option<T>,
        mut bind: impl FnMut(&mut T, Surface, u32, &Attachment, &Target) -> bool,
        mut pool: impl FnMut(&mut T, u32) -> bool,
        mut retire: impl FnMut() -> bool,
        start: impl FnOnce(&mut T, bool) -> bool,
    ) -> Diagnostic {
        let plan = Pass::new(
            self.width,
            self.height,
            self.samples,
            self.layers,
            self.depth.pixel_format,
            self.stencil.pixel_format,
        );
        match plan.status {
            Status::Samples => {
                return error(format_args!(
                    "attachments with {} samples: V3D's tile buffer holds 1 or 4",
                    self.samples
                ));
            }
            Status::Layers => {
                return error(format_args!(
                    "{} layers: V3D's binner takes at most {MAX_LAYERS}",
                    plan.layers
                ));
            }
            Status::MultisampleArray => {
                return error(format_args!(
                    "{} layers of multisampled attachments (no 2D multisample array textures)",
                    plan.layers
                ));
            }
            _ => {}
        }
        let Some(mut pass) = allocate(&plan) else {
            return error(format_args!("out of memory"));
        };

        // Empty slots still count up to the last bound color. Only a pass
        // that loads all active targets can restrict rendering to draw bounds.
        let mut count = 0;
        let mut all_load = true;
        for (slot, attachment) in self.color.iter().enumerate() {
            let index = slot as u32;
            let color = attachment.color(&plan, index, formats);
            match color.status {
                Status::Unused => continue,
                Status::Ready => {}
                _ => return color.diagnostic(attachment, index),
            }
            if !bind(&mut pass, Surface::Color, index, attachment, &color) {
                return error(format_args!("out of memory"));
            }
            // Validate the resolve only after the primary surface has been
            // wrapped. Allocate a supplied resolve even for a late store.
            let resolve = attachment.resolve(&plan, color.format, formats);
            match resolve.status {
                Status::Ready => {
                    if !bind(&mut pass, Surface::Resolve, index, attachment, &resolve) {
                        return error(format_args!("out of memory"));
                    }
                }
                Status::Unused => {}
                _ => return resolve.diagnostic(attachment, index),
            }
            count = index + 1;
            all_load &= color.load == 1;
        }
        while !pool(&mut pass, count) {
            if !retire() {
                return error(format_args!("too many render passes in flight"));
            }
        }
        if plan.zs_on {
            for (stencil, surface, attachment) in [
                (false, Surface::Depth, &self.depth),
                (true, Surface::Stencil, &self.stencil),
            ] {
                let target = attachment.depth_stencil(&plan, stencil, formats);
                let index = u32::from(stencil);
                match target.status {
                    Status::Unused => continue,
                    Status::Ready => {}
                    _ => return target.diagnostic(attachment, index),
                }
                if !bind(&mut pass, surface, index, attachment, &target) {
                    return error(format_args!("out of memory"));
                }
            }
        }
        if !start(&mut pass, all_load) {
            return error(format_args!(
                "render job set-up failed ({}x{}, {count} targets)",
                self.width, self.height
            ));
        }
        Diagnostic { text: [0; 192] }
    }
}

impl Descriptor {
    pub(crate) fn clears(&self) -> (f32, u8) {
        let depth = if self.depth.pixel_format != 0 {
            self.depth.clear[0] as f32
        } else {
            1.0
        };
        let stencil = if self.stencil.pixel_format != 0 {
            self.stencil.clear[1] as u8
        } else {
            0
        };
        (depth, stencil)
    }

    pub(crate) fn job(&self, targets: u32) -> crate::resources::Job {
        crate::resources::Job {
            targets,
            samples: self.samples,
            layers: self.layers,
            jobs: 0,
            depth_stencil: self.depth.pixel_format != 0 || self.stencil.pixel_format != 0,
        }
    }
}

impl Surface {
    pub(crate) fn client(self, a: &Attachment, bytes: u32) -> crate::resources::Client {
        let (handle, va, clean, discard) = if matches!(self, Self::Resolve) {
            (
                a.resolve_handle,
                a.resolve_va,
                a.resolve_gpu_clean,
                a.resolve_no_post_sync,
            )
        } else {
            (a.handle, a.va, a.gpu_clean, a.no_post_sync)
        };
        crate::resources::Client::new(handle, va, bytes, clean != 0, discard != 0, false)
    }
}
