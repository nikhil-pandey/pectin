//! Order a Metal draw, including the subdraws for a shader's stencil output.
//! The encoder retains all shader, upload and job pointers.
#[cfg(test)]
pub(crate) mod parity;

use super::{StencilStep, stencil_draws};
use crate::resources::Capacity;
use crate::texture::{SLOTS, tmu};
use core::mem::offset_of;
use pectin_graphics_layout::image::format::BGR10_XR;

pub(crate) fn writes_memory(vertex_read_only: bool, fragment_read_only: bool) -> bool {
    !vertex_read_only || !fragment_read_only
}

pub(crate) fn can_join(
    fixed: bool,
    vertex_read_only: bool,
    fragment_read_only: bool,
    vertex_textures: u32,
    fragment_textures: u32,
) -> bool {
    fixed
        && !writes_memory(vertex_read_only, fragment_read_only)
        && vertex_textures == 0
        && fragment_textures == 0
}

pub(crate) fn unsampled(fragment: bool, vertex: u32, textures: u32, sampled: u32) -> u32 {
    if fragment {
        tmu::unsampled(textures, sampled)
    } else {
        vertex
    }
}

// Check the enable flag again for each event. A short
// write preserves the same 159-byte prefix as the native 160-byte buffer,
// even when truncation splits a non-UTF-8 pipeline name.
pub(crate) fn trace(format: impl FnOnce(&mut &mut [u8]) -> std::io::Result<()>) {
    use pectin_graphics_v3d::compiler as v3d;
    if v3d::tracing() {
        let mut event = [0u8; 159];
        let mut dst = &mut event[..];
        let _ = format(&mut dst);
        let len = 159 - dst.len();
        v3d::append_trace(&event[..len]);
    }
}

// Large passes include vertex details. Texture bindings and shadow copies
// use the same threshold independently of the pass size.
pub(crate) fn trace_size(width: u32, height: u32) -> bool {
    width >= 1280 && height >= 720
}

pub(crate) fn trace_bindings(
    mask: u32,
    raster: u32,
    mut dimensions: impl FnMut(usize) -> Option<(u32, u32)>,
) -> [u8; SLOTS] {
    let mut modes = [0; SLOTS];
    for (slot, mode) in modes.iter_mut().enumerate() {
        let bit = 1 << slot;
        if mask & bit != 0 && dimensions(slot).is_some_and(|(w, h)| trace_size(w, h)) {
            *mode = if raster & bit != 0 { b'R' } else { b'A' };
        }
    }
    modes
}

pub(crate) fn texture_log(
    mask: u32,
    mut texture: impl FnMut(usize) -> (u32, u32, u32),
) -> [u8; 256] {
    use std::io::Write;

    // The log includes unbound slots. Leave the original 48-byte margin
    // before starting another entry so the list always ends in a NUL.
    let mut text = [0; 256];
    let mut dst = &mut text[..];
    for slot in 0..SLOTS {
        if dst.len() <= 48 {
            break;
        }
        if mask & (1 << slot) != 0 {
            let (format, width, height) = texture(slot);
            let _ = write!(dst, " t{slot}:{format}/{width}x{height}");
        }
    }
    text
}

#[repr(C)]
#[derive(Default)]
#[cfg_attr(test, derive(Clone, Copy))]
pub(crate) struct Batch {
    pub(crate) samples: u32,
    pub(crate) pass_samples: u32,
    pub(crate) targets: u32,
    pub(crate) layers: u32,
    pub(crate) pass_format: u32,
    pub(crate) pipeline_format: u32,
    pub(crate) first_attached: bool,
    pub(crate) reads_addresses: [bool; 2],
    pub(crate) vertex_read_only: bool,
    pub(crate) fragment_read_only: bool,
    pub(crate) fixed_position: bool,
    pub(crate) stencil: bool,
    pub(crate) front_compare: u8,
    pub(crate) back_compare: u8,
    pub(crate) front_pass: u8,
    pub(crate) back_pass: u8,
    pub(crate) depth_compare: u8,
    pub(crate) depth_bounds: bool,
    pub(crate) front_mask: u8,
    pub(crate) back_mask: u8,
    pub(crate) depth_write: bool,
}

// Sample these counts after binding vertices and before making texture copies.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Budget {
    pub(crate) draws: u32,
    pub(crate) units: u32,
    pub(crate) buffers: u32,
    pub(crate) new_buffers: u32,
    pub(crate) new_copies: u32,
    pub(crate) shadows: u32,
    pub(crate) transient_depth: bool,
    pub(crate) transient_stencil: bool,
}

#[repr(u8)]
#[cfg_attr(test, derive(Clone, Copy, Debug, PartialEq))]
pub(crate) enum Step {
    NonEmpty,
    Prepare,
    ValuesVariant,
    GeneralVariant,
    Lock,
    Params,
    BindVertex,
    BindFragment,
    BindUsed,
    Targets,
    Viewport,
    Visibility,
    Counter,
    Vertices,
    HasRoom,
    SplitResources,
    SplitList,
    BindTexture,
    Buffers,
    Encode,
    MarkWrite,
    BoundsSlot,
    Fixed,
    Clip,
    Finish = 25,
}

pub(crate) const MAX_JOB_BUFFERS: u32 = 64;

pub(crate) enum Error {
    Stencil,
    Format,
    Samples { pipeline: u32, pass: u32 },
    Targets { pipeline: u32, pass: u32 },
    DrawSize,
    Buffers(u32),
    Encoding,
    Parameters,
    Upload,
    Wrap,
    Index,
    VertexFull,
    VertexUnbound(u8),
    TextureChanged(u8),
}

type Perform<'a> = dyn FnMut(Step, u32) -> u32 + 'a;

fn reject(report: &dyn Fn(Error), error: Error) -> bool {
    report(error);
    false
}

impl Batch {
    pub(crate) fn run(
        self,
        mut stencil: impl FnMut(StencilStep),
        mut perform: impl FnMut(Step, u32) -> u32,
        mut budget: impl FnMut() -> Budget,
        report: impl Fn(Error),
    ) -> bool {
        if !self.stencil {
            return self.draw(&mut perform, &mut budget, &report);
        }
        // Repeated draws are valid only for always-passing tests and replace.
        if self.front_compare != 7
            || self.back_compare != 7
            || self.front_pass != 2
            || self.back_pass != 2
            || self.depth_compare != 7
            || self.depth_bounds
        {
            return reject(&report, Error::Stencil);
        }
        let draws = stencil_draws(self.front_mask, self.back_mask, self.depth_write);
        for step in draws.steps.into_iter().take(usize::from(draws.count)) {
            stencil(step);
            if !self.draw(&mut perform, &mut budget, &report) {
                return false;
            }
        }
        true
    }

    fn draw(
        &self,
        perform: &mut Perform<'_>,
        budget: &mut impl FnMut() -> Budget,
        report: &dyn Fn(Error),
    ) -> bool {
        use Step::*;
        if self.first_attached
            && self.targets != 0
            && (self.pipeline_format == BGR10_XR) != (self.pass_format == BGR10_XR)
        {
            return reject(report, Error::Format);
        }
        if self.samples != self.pass_samples {
            return reject(
                report,
                Error::Samples {
                    pipeline: self.samples,
                    pass: self.pass_samples,
                },
            );
        }
        if perform(NonEmpty, 0) == 0 {
            return true;
        }
        if perform(Prepare, 0) == 0 {
            return false;
        }

        // Variant acquisition may wait for a compiler. Only failures from
        // this point on mark the pass failed, including a missing variant.
        let ready = perform(ValuesVariant, 0) != 0 || perform(GeneralVariant, 0) != 0;
        perform(Lock, 0);
        let ok = ready && self.encode(perform, budget, report);
        perform(Finish, u32::from(ok));
        ok
    }

    fn encode(
        &self,
        perform: &mut Perform<'_>,
        budget: &mut impl FnMut() -> Budget,
        report: &dyn Fn(Error),
    ) -> bool {
        use Step::*;
        let read_only = !writes_memory(self.vertex_read_only, self.fragment_read_only);
        if perform(Params, 0) == 0
            || perform(BindVertex, 0) == 0
            || perform(BindFragment, 0) == 0
            || (self.reads_addresses.contains(&true)
                && perform(BindUsed, u32::from(read_only)) == 0)
        {
            return false;
        }
        let pass = perform(Targets, 0);
        if pass < self.targets {
            return reject(
                report,
                Error::Targets {
                    pipeline: self.targets,
                    pass,
                },
            );
        }
        if perform(Viewport, 0) == 0 {
            return true; // Empty scissor. The draw covers no pixels.
        }
        let visibility = perform(Visibility, 0);
        if visibility != 0 && perform(Counter, visibility - 1) == 0 {
            return false;
        }
        if perform(Vertices, 0) == 0 {
            return false;
        }
        if !budget().bind(self.layers, perform, report) {
            return false;
        }
        if perform(Encode, 0) == 0 {
            return reject(report, Error::Encoding);
        }
        if !read_only {
            perform(MarkWrite, 0);
        }
        let slot = perform(BoundsSlot, 0);
        if (1..=64).contains(&slot) {
            let fixed = self.fixed_position && perform(Fixed, slot - 1) != 0;
            if !fixed && read_only {
                perform(Clip, slot - 1);
            }
        }
        true
    }
}

impl Budget {
    fn bind(self, layers: u32, perform: &mut Perform<'_>, report: &dyn Fn(Error)) -> bool {
        use Step::*;
        let room = Capacity {
            buffers: self
                .buffers
                .wrapping_add(self.new_buffers)
                .wrapping_add(self.new_copies),
            shadows: self.shadows.wrapping_add(self.units),
            transient_depth: self.transient_depth,
            transient_stencil: self.transient_stencil,
        }
        .room(layers);

        // A split releases the previous job's texture copies. Never split
        // an empty job, and prefer a resource split over a list split.
        if self.draws != 0 {
            if room.resources_full {
                if perform(SplitResources, 0) == 0 {
                    return false;
                }
            } else if perform(HasRoom, room.indirect) == 0 && perform(SplitList, 0) == 0 {
                return false;
            }
        }
        for unit in 0..self.units {
            if perform(BindTexture, unit) == 0 {
                return false;
            }
        }
        if perform(HasRoom, room.indirect) == 0 {
            return reject(report, Error::DrawSize);
        }
        let buffers = perform(Buffers, 0);
        if buffers > MAX_JOB_BUFFERS {
            return reject(report, Error::Buffers(buffers));
        }
        true
    }
}

const _: () = {
    assert!(size_of::<Batch>() == 40 && align_of::<Batch>() == 4);
    assert!(offset_of!(Batch, samples) == 0 && offset_of!(Batch, pass_samples) == 4);
    assert!(offset_of!(Batch, targets) == 8 && offset_of!(Batch, layers) == 12);
    assert!(offset_of!(Batch, pass_format) == 16 && offset_of!(Batch, pipeline_format) == 20);
    assert!(offset_of!(Batch, first_attached) == 24 && offset_of!(Batch, reads_addresses) == 25);
    assert!(
        offset_of!(Batch, vertex_read_only) == 27 && offset_of!(Batch, fragment_read_only) == 28
    );
    assert!(offset_of!(Batch, fixed_position) == 29 && offset_of!(Batch, stencil) == 30);
    assert!(offset_of!(Batch, front_compare) == 31 && offset_of!(Batch, back_compare) == 32);
    assert!(offset_of!(Batch, front_pass) == 33 && offset_of!(Batch, back_pass) == 34);
    assert!(offset_of!(Batch, depth_compare) == 35 && offset_of!(Batch, depth_bounds) == 36);
    assert!(offset_of!(Batch, front_mask) == 37 && offset_of!(Batch, back_mask) == 38);
    assert!(offset_of!(Batch, depth_write) == 39);
    assert!(size_of::<Budget>() == 28 && align_of::<Budget>() == 4);
    assert!(offset_of!(Budget, draws) == 0 && offset_of!(Budget, units) == 4);
    assert!(offset_of!(Budget, buffers) == 8 && offset_of!(Budget, new_buffers) == 12);
    assert!(offset_of!(Budget, new_copies) == 16 && offset_of!(Budget, shadows) == 20);
    assert!(
        offset_of!(Budget, transient_depth) == 24 && offset_of!(Budget, transient_stencil) == 25
    );
};
