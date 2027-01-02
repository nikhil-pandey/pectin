//! Borrow field addresses once for the normalized draw. Inactive
//! slots, program fields and unused matrix coefficients may be uninitialized.

#![allow(unsafe_code, reason = "Borrowing active fields of a native draw")]

#[cfg(test)]
#[path = "keys_test.rs"]
mod tests;

use super::descriptor::{ClientDraw, Draw, Source};
use crate::batch::SurfaceRef;
use crate::compositor::{RGBA16F, X420, YCC_2P};
use crate::geometry::{BlurSource, MAX_TRIANGLES, Point, Rect, Vertex};
use crate::geometry_ffi::CoverageInputs;
use crate::pipeline::{self, Pipeline, Texture};
use crate::stage;
use crate::stage::Stages;
use crate::stage::{
    BLUR, COPY_CLAMP, CS_BLUR, CS_CAP_DS, GLASS_TEX, HDR_BACKDROP_QUARTER, Raster, VBLUR,
};
use core::ffi::CStr;

pub(crate) struct Inputs {
    pub(crate) dst: SurfaceRef,
    pub(crate) textures: [*const Source; 2],
    pub(crate) vertices: *const *const Vertex,
    pub(crate) count: *const u32,
    pub(crate) offsets: *const Point,
    pub(crate) taps: *const i32,
    pub(crate) valid: *const *const u8,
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

impl Inputs {
    /// # Safety
    /// Keep the validated draw alive through recording. Stage selection
    /// initialized texfn and target validation inspected the destination.
    pub(super) unsafe fn project(draw: Draw) -> Self {
        let draw = draw.cast::<ClientDraw>();
        // SAFETY: Lend addresses for every other field, including the
        // vertices and both textures. Their consumers check which are active.
        unsafe {
            Self {
                dst: (*draw).dst.reference,
                textures: [
                    &raw const (*draw).textures[0],
                    &raw const (*draw).textures[1],
                ],
                vertices: &raw const (*draw).verts,
                count: &raw const (*draw).count,
                offsets: (&raw const (*draw).blur_off).cast(),
                taps: &raw const (*draw).blur_taps,
                valid: &raw const (*draw).vok,
                format: (*draw).dst.fmt,
                texture_fn: (*draw).texfn,
                divide_alpha: &raw const (*draw).blur_div_a,
                symmetry: &raw const (*draw).blur_sym,
                variable: (&raw const (*draw).vb).cast(),
                edge: &raw const (*draw).copy_edge,
                copy: &raw const (*draw).copy_rc,
                glass_matrix: &raw const (*draw).glass_cm_ok,
                glass_complement: &raw const (*draw).glass_mlc,
                unbounded: &raw const (*draw).unbounded,
            }
        }
    }

    /// # Safety
    /// Supply the normalized stages and accepted raster for this live draw.
    /// Each operation initializes only its selected fields. The diagnostic
    /// reader holds g_lock and cannot mutate client data.
    pub(super) unsafe fn settings(
        &self,
        stages: &Stages,
        raster: &Raster,
        off: impl FnOnce(&CStr) -> bool,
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
                    off(c"copytrim")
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
    pub(super) unsafe fn texture(
        &self,
        slot: usize,
        format: i32,
        off: impl FnOnce(&CStr) -> bool,
    ) -> Texture {
        let source = self.textures[slot];
        // SAFETY: A used texture exposes its parameter pointer. The opcode
        // list is initialized only if that pointer is present.
        let program = unsafe {
            if !(*source).parameters.is_null() && pipeline::program_supported((*source).program) {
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
                || off(c"videofilter"),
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

impl ClientDraw {
    /// # Safety
    /// Supply a normalized and validated draw with its clip, write mask,
    /// vertex count and the six blend bytes only for a custom state.
    pub(super) unsafe fn raster(draw: Draw) -> stage::Draw {
        let draw = draw.cast::<Self>();
        // SAFETY: The custom blend branch is the only one that reads state.
        unsafe {
            let blend = (*draw).blend;
            stage::Draw {
                format: (*draw).dst.fmt,
                blend,
                state: if blend == stage::STATE {
                    (*draw).blend_state
                } else {
                    [0; 6]
                },
                mask: (*draw).write_mask,
                clip: Rect {
                    x0: (*draw).clip_x0,
                    y0: (*draw).clip_y0,
                    x1: (*draw).clip_x1,
                    y1: (*draw).clip_y1,
                },
                target: [(*draw).dst.width, (*draw).dst.height],
                vertices: (*draw).count,
                strip: (*draw).strip != 0,
            }
        }
    }

    /// # Safety
    /// Supply a validated blur with a live first texture.
    pub(super) unsafe fn blur_source(draw: Draw) -> BlurSource {
        let draw = draw.cast::<Self>();
        // SAFETY: CPU textures lend neither a BO offset nor a clean flag.
        unsafe {
            let src = &raw const (*draw).textures[0];
            let handle = (*src).reference.handle;
            BlurSource {
                taps: (*draw).blur_taps,
                symmetry: (*draw).blur_sym,
                dst_width: (*draw).dst.width,
                dst_height: (*draw).dst.height,
                handle,
                width: (*src).width,
                height: (*src).height,
                pitch: (*src).pitch,
                offset: if handle != 0 { (*src).offset } else { 0 },
                format: (*src).fmt,
                clean: handle != 0 && (*src).clean != 0,
                normalized: (*src).normalized != 0,
                linear: (*src).linear != 0,
            }
        }
    }

    /// # Safety
    /// Supply a live admitted draw and disjoint initialized scratch arrays
    /// under g_lock. Retain all pointers through the last coverage query.
    pub(super) unsafe fn coverage(
        draw: Draw,
        touch: *mut [Rect; MAX_TRIANGLES],
        full: *mut [Rect; MAX_TRIANGLES / 2],
    ) -> CoverageInputs {
        let draw = draw.cast::<Self>();
        // SAFETY: Emission requires the client's vertex and validity pointers.
        unsafe {
            CoverageInputs {
                vertices: (*draw).verts,
                valid: (*draw).vok,
                touch,
                full,
                strip: (*draw).strip != 0,
            }
        }
    }
}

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
}
