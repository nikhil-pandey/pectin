//! render.h borrows field addresses once for the normalized draw. Inactive
//! slots, program fields and unused matrix coefficients may be uninitialized.

use crate::batch::SurfaceRef;
use crate::compositor::{RGBA16F, X420, YCC_2P};
use crate::drawing::Stages;
use crate::geometry::Point;
use crate::geometry_ffi::Vertex;
use crate::order::Jobs;
use crate::pipeline::{self, Pipeline, Texture};
use crate::stage::{
    BLUR, COPY_CLAMP, CS_BLUR, CS_CAP_DS, GLASS_TEX, HDR_BACKDROP_QUARTER, Raster, VBLUR,
};

// Checked prefix of mfws_surface. Never form a reference to the entire
// texture, even after the controller has validated its active fields.
#[repr(C)]
pub(crate) struct Source {
    pub(crate) reference: SurfaceRef,
    pub(crate) va: u32,
    pub(crate) offset: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pitch: u32,
    layout: [u32; 3],
    pub(crate) normalized: i32,
    linear: i32,
    next_level: [u32; 4],
    pub(crate) next_mix: f32,
    planes: [u8; 28],
    chroma_width: u32,
    chroma_height: u32,
    matrix: [f32; 12],
    program: u32,
    parameters: *const f32,
    clamp: u8,
}

#[repr(C)]
pub(crate) struct Inputs {
    pub(crate) dst: SurfaceRef,
    pub(crate) textures: [*const Source; 2],
    pub(crate) vertices: *const *const Vertex,
    pub(crate) count: *const u32,
    pub(crate) offsets: *const Point,
    pub(crate) taps: *const i32,
    pub(crate) valid: *const *const u8,
    pub(crate) scale: extern "C" fn(f32, f32, f32) -> f32,
    format: i32,
    texture_fn: i32,
    divide_alpha: *const i32,
    symmetry: *const i32,
    variable: *const f32,
    edge: *const i32,
    copy: *const [f32; 4],
    glass_matrix: *const i32,
    glass_complement: *const f32,
    unbounded: *const i32,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Source>() == 176 && align_of::<Source>() == 8);
    assert!(offset_of!(Source, reference) == 0 && offset_of!(Source, va) == 8);
    assert!(offset_of!(Source, offset) == 12 && offset_of!(Source, width) == 16);
    assert!(offset_of!(Source, height) == 20 && offset_of!(Source, pitch) == 24);
    assert!(offset_of!(Source, normalized) == 40 && offset_of!(Source, linear) == 44);
    assert!(offset_of!(Source, next_mix) == 64 && offset_of!(Source, chroma_width) == 96);
    assert!(offset_of!(Source, chroma_height) == 100 && offset_of!(Source, matrix) == 104);
    assert!(offset_of!(Source, program) == 152 && offset_of!(Source, parameters) == 160);
    assert!(offset_of!(Source, clamp) == 168);
    assert!(size_of::<Inputs>() == 144 && align_of::<Inputs>() == 8);
    assert!(offset_of!(Inputs, dst) == 0 && offset_of!(Inputs, textures) == 8);
    assert!(offset_of!(Inputs, vertices) == 24 && offset_of!(Inputs, count) == 32);
    assert!(offset_of!(Inputs, offsets) == 40 && offset_of!(Inputs, taps) == 48);
    assert!(offset_of!(Inputs, valid) == 56 && offset_of!(Inputs, scale) == 64);
    assert!(offset_of!(Inputs, format) == 72 && offset_of!(Inputs, texture_fn) == 76);
    assert!(offset_of!(Inputs, divide_alpha) == 80 && offset_of!(Inputs, symmetry) == 88);
    assert!(offset_of!(Inputs, variable) == 96 && offset_of!(Inputs, edge) == 104);
    assert!(offset_of!(Inputs, copy) == 112 && offset_of!(Inputs, glass_matrix) == 120);
    assert!(offset_of!(Inputs, glass_complement) == 128 && offset_of!(Inputs, unbounded) == 136);
};

impl Inputs {
    /// # Safety
    /// Supply the first recorded blur's validated tap pairs and first
    /// texture. Unused trailing tap storage may be uninitialized.
    pub(super) unsafe fn blur_reach(&self) -> i32 {
        let source = self.textures[0];
        // SAFETY: Only the first recorded blur reaches this diagnostic.
        let (count, width, height) = unsafe { (*self.taps, (*source).width, (*source).height) };
        // SAFETY: The normalized blur provides one through eight pairs.
        let offsets = unsafe { core::slice::from_raw_parts(self.offsets, count as usize) };
        crate::draw_plan::blur_reach(offsets, width, height)
    }

    /// # Safety
    /// Supply the normalized stages and accepted raster for this live draw.
    /// Each operation initializes only its selected fields. The diagnostic
    /// reader holds g_lock and cannot mutate client data.
    pub(super) unsafe fn settings(
        &self,
        stages: &Stages,
        raster: &Raster,
        jobs: &impl Jobs,
    ) -> Pipeline {
        let mut settings = Pipeline {
            op: stages.op,
            inputs: stages.inputs.map(|input| input as u32),
            formats: stages.formats.map(|format| format as u32),
            linear: core::array::from_fn(|slot| {
                // SAFETY: Only a used texture provides its filtering mode.
                u32::from(stages.used[slot] && unsafe { (*self.textures[slot]).linear != 0 })
            }),
            target: self.format,
            hardware_blend: raster.hardware_blend as u32,
            shader_blend: raster.shader_blend as u32,
            texture_fn: self.texture_fn as u32,
            ..Pipeline::default()
        };
        match stages.op {
            BLUR | CS_BLUR => {
                // SAFETY: Both blur modes supply the divisor flag and tap
                // count. Only the original image blur has a symmetry mode.
                unsafe {
                    settings.divide_alpha = u32::from(*self.divide_alpha != 0);
                    settings.taps = *self.taps;
                    if stages.op == BLUR {
                        settings.symmetry = *self.symmetry as u32;
                    }
                }
            }
            VBLUR => {
                // SAFETY: Read only the selected entries of the 14-float
                // variable-blur block, retaining its original channel order.
                settings.variable = [2, 9, 10, 11].map(|i| unsafe { self.variable.add(i).read() });
            }
            COPY_CLAMP | CS_CAP_DS | HDR_BACKDROP_QUARTER => {
                // SAFETY: All three copy modes expose the edge selector.
                settings.edge = unsafe { *self.edge } as u32;
                if pipeline::copy_trim(stages.op, settings.edge, stages.formats[0], || {
                    jobs.off(c"copytrim")
                }) {
                    settings.trim = 1;
                    let source = self.textures[0];
                    // SAFETY: Only a trimmable copy supplies these four
                    // clamp coordinates and the first texture's dimensions.
                    unsafe {
                        settings.copy = *self.copy;
                        settings.size = [(*source).width, (*source).height];
                    }
                }
            }
            GLASS_TEX => {
                // SAFETY: The glass stage exposes a complement only when
                // the matrix flag is set.
                unsafe {
                    settings.glass_matrix = u32::from(*self.glass_matrix != 0);
                    if settings.glass_matrix != 0 {
                        settings.glass_complement = *self.glass_complement;
                    }
                }
            }
            _ => {}
        }
        settings
    }

    /// # Safety
    /// Supply the locked live draw after target validation.
    pub(super) unsafe fn unbounded(&self) -> bool {
        // SAFETY: Only an RGBA16F target exposes the unbounded mode.
        self.format == RGBA16F && unsafe { *self.unbounded != 0 }
    }

    /// # Safety
    /// Supply a used slot and its normalized format from this locked draw.
    /// Only two-plane linear inputs require the filter's matrix coefficients.
    pub(super) unsafe fn texture(&self, slot: usize, format: i32, jobs: &impl Jobs) -> Texture {
        let source = self.textures[slot];
        // SAFETY: A used texture exposes its parameter pointer. The opcode
        // list is initialized only if that pointer is present.
        let program = unsafe {
            if !(*source).parameters.is_null() && crate::color::program_supported((*source).program)
            {
                (*source).program
            } else {
                0
            }
        };
        // SAFETY: The used texture has a filtering mode. Only a linear
        // two-plane texture reaches the chroma size and matrix projection.
        let linear = unsafe { (*source).linear != 0 };
        let texels = linear && matches!(format, YCC_2P | X420) && {
            // SAFETY: The validated two-plane texture has both extents.
            let (size, chroma, pitch) = unsafe {
                (
                    [(*source).width, (*source).height],
                    [(*source).chroma_width, (*source).chroma_height],
                    (*source).pitch,
                )
            };
            pipeline::video_texels(
                size,
                chroma,
                pitch,
                // SAFETY: The filter reads only initialized coefficients
                // in the original short-circuit order.
                |i| unsafe { (*source).matrix[i] },
                || jobs.off(c"videofilter"),
            )
        };
        // SAFETY: Every used texture exposes the mip mix. Only a valid,
        // nonzero color program exposes its clamp flag.
        unsafe {
            Texture {
                program,
                next_mix: (*source).next_mix,
                clamp: program != 0 && (*source).clamp != 0,
                texels,
            }
        }
    }
}
