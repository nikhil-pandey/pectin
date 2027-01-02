//! Project the active client fields and preserve opaque parameter bytes.
#![allow(
    unsafe_code,
    reason = "Lending fields of a partly initialized native draw"
)]

#[cfg(test)]
#[path = "parameters_test.rs"]
mod tests;

use super::descriptor::{ClientDraw, Draw};
use crate::compositor::{X420, YCC_2P};
use crate::params::{Input, PROGRAM_BYTES, SB_VCM, TextureInput};
use crate::pipeline;
use crate::stage::{BLUR, BVC, CS_BLUR, CS_CAP_DS, GLASS_TEX, Raster, Stages, VCM};
use core::mem::MaybeUninit;

impl ClientDraw {
    /// # Safety
    /// Call only after nonempty vertex emission. Keep the native draw,
    /// texture matrices and selected program blocks live and immutable for
    /// the stage borrow. Scalars must be initialized for their active uses.
    pub(super) unsafe fn parameters<'a>(
        draw: Draw,
        stages: &'a Stages,
        raster: &Raster,
        pitch: [u32; 2],
        alpha_offset: [u32; 2],
        alpha_pitch: [u32; 2],
        key: u64,
    ) -> Input<'a> {
        let draw = draw.cast::<Self>();
        let op = stages.op;
        // SAFETY: The scalar guards match parameter_fields in params.h.
        // Every reference below points at a MaybeUninit word, byte or array
        // with the same width and alignment as its native field.
        let mut input = unsafe {
            Input {
                op,
                texfn: (*draw).texfn,
                sb: raster.shader_blend,
                mask: raster.mask,
                glass_ok: (*draw).glass_ok,
                glass_cm_ok: if op == GLASS_TEX {
                    (*draw).glass_cm_ok
                } else {
                    0
                },
                vcm_ok: if matches!(op, BVC | VCM) {
                    (*draw).vcm_ok
                } else {
                    0
                },
                bvcm_ok: if raster.shader_blend == SB_VCM {
                    (*draw).bvcm_ok
                } else {
                    0
                },
                taps: if matches!(op, BLUR | CS_BLUR) {
                    (*draw).blur_taps
                } else {
                    0
                },
                edge: if matches!(op, CS_CAP_DS | CS_BLUR) {
                    (*draw).copy_edge
                } else {
                    0
                },
                blend_state: &*(&raw const (*draw).blend_state).cast(),
                st: &*(&raw const (*draw).st).cast(),
                glass: &*(&raw const (*draw).glass).cast(),
                glass_cm: &*(&raw const (*draw).glass_cm).cast(),
                glass_op: &*(&raw const (*draw).glass_op).cast(),
                glass_mlc: &*(&raw const (*draw).glass_mlc).cast(),
                tf: &*(&raw const (*draw).tf).cast(),
                vcm: &*(&raw const (*draw).vcm).cast(),
                vcm_p: &*(&raw const (*draw).vcm_p).cast(),
                bvcm: &*(&raw const (*draw).bvcm).cast(),
                bvcm_p: &*(&raw const (*draw).bvcm_p).cast(),
                blur_off: &*(&raw const (*draw).blur_off).cast(),
                blur_w: &*(&raw const (*draw).blur_w).cast(),
                blur_edr: &*(&raw const (*draw).blur_edr).cast(),
                vb: &*(&raw const (*draw).vb).cast(),
                vb_edr: &*(&raw const (*draw).vb_edr).cast(),
                hk: &*(&raw const (*draw).hk).cast(),
                sdf_k: &*(&raw const (*draw).sdf_k).cast(),
                copy_rc: &*(&raw const (*draw).copy_rc).cast(),
                tex: [TextureInput::default(), TextureInput::default()],
            }
        };
        for (slot, format) in stages.textures() {
            // SAFETY: Only active stages reach this loop. Borrow the YCC
            // matrix and program bytes as MaybeUninit arrays, including any
            // padding. Never inspect a program pointer for an unassigned ID.
            let mut texture = unsafe {
                let src = &raw const (*draw).textures[slot];
                TextureInput {
                    format,
                    normalized: (*src).normalized,
                    width: (*src).width,
                    height: (*src).height,
                    pitch: pitch[slot],
                    alpha_off: alpha_offset[slot],
                    alpha_pitch: alpha_pitch[slot],
                    next_mix: (*src).next_mix,
                    ycc: Some(&*(&raw const (*src).matrix).cast()),
                    program: if pipeline::program_index(key, slot).is_some() {
                        (*src)
                            .parameters
                            .cast::<[MaybeUninit<u8>; PROGRAM_BYTES]>()
                            .as_ref()
                    } else {
                        None
                    },
                    ..TextureInput::default()
                }
            };
            // SAFETY: Only two-plane video supplies chroma dimensions.
            // A positive mix makes the next mip level's layout available.
            unsafe {
                let src = &raw const (*draw).textures[slot];
                if matches!(format, YCC_2P | X420) {
                    texture.c_width = (*src).chroma_width;
                    texture.c_height = (*src).chroma_height;
                }
                if texture.next_mix > 0.0 {
                    texture.next = [
                        (*src).next_width,
                        (*src).next_height,
                        (*src).next_pitch,
                        (*src).next_offset,
                    ];
                }
            }
            input.tex[slot] = texture;
        }
        input
    }
}
