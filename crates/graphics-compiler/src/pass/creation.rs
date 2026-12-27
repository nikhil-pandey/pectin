//! Ordered creation of a Metal render pass. Native code owns each resource
//! from the moment it is allocated and unwinds the partial pass on error.

use super::{Attachment, Diagnostic, Formats, MAX_LAYERS, Pass, Status, Target};
use core::mem::offset_of;
use std::io::Write;

#[repr(C)]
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
pub(crate) enum Surface {
    Color,
    Resolve,
    Depth,
    Stencil,
}

fn error(message: core::fmt::Arguments<'_>) -> Diagnostic {
    let mut text = [0; 192];
    let _ = (&mut text[..191]).write_fmt(message);
    Diagnostic { text }
}

impl Descriptor {
    pub(crate) fn begin(
        &self,
        formats: &Formats,
        mut allocate: impl FnMut(&Pass) -> bool,
        mut bind: impl FnMut(Surface, u32, &Attachment, &Target) -> bool,
        mut pool: impl FnMut(u32) -> bool,
        mut retire: impl FnMut() -> bool,
        mut start: impl FnMut(bool) -> bool,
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
        if !allocate(&plan) {
            return error(format_args!("out of memory"));
        }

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
            if !bind(Surface::Color, index, attachment, &color) {
                return error(format_args!("out of memory"));
            }
            // Validate the resolve only after the primary surface has been
            // wrapped. Allocate a supplied resolve even for a late store.
            let resolve = attachment.resolve(&plan, color.format, formats);
            match resolve.status {
                Status::Ready => {
                    if !bind(Surface::Resolve, index, attachment, &resolve) {
                        return error(format_args!("out of memory"));
                    }
                }
                Status::Unused => {}
                _ => return resolve.diagnostic(attachment, index),
            }
            count = index + 1;
            all_load &= color.load == 1;
        }
        while !pool(count) {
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
                if !bind(surface, index, attachment, &target) {
                    return error(format_args!("out of memory"));
                }
            }
        }
        if !start(all_load) {
            return error(format_args!(
                "render job set-up failed ({}x{}, {count} targets)",
                self.width, self.height
            ));
        }
        Diagnostic { text: [0; 192] }
    }
}
