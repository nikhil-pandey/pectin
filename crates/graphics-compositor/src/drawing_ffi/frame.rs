//! Projections after validation. Keep unused words opaque through parameter
//! emission and never retain native client pointers beyond the draw.

use super::client::{ClientDraw, Source};
use super::{Draw, DrawOps};
use crate::compositor::{X420, YCC_2P};
use crate::display::Target;
use crate::drawing::{Bound, Stages};
use crate::geometry::{BlurSource, MAX_TRIANGLES, Rect};
use crate::geometry_ffi::CoverageInputs;
use crate::params::{Input, PROGRAM_BYTES, SB_VCM, TextureInput};
use crate::pipeline;
use crate::stage::{self, BLUR, BVC, CS_BLUR, CS_CAP_DS, GLASS_TEX, Raster, VCM};
use crate::validation::{Surface, presentation::Quad};
use core::mem::MaybeUninit;

impl Source {
    /// # Safety
    /// The nonempty client surface lends handle, dimensions and format.
    /// Only a nonzero handle requires the GPU storage fields.
    pub(super) unsafe fn clear_fields(dst: *const Self) -> Surface {
        // SAFETY: As in clear_fields, ignore storage on CPU-only inputs.
        unsafe {
            let mut fields = Surface {
                handle: (*dst).reference.handle,
                width: (*dst).width,
                height: (*dst).height,
                fmt: (*dst).fmt,
                ..Surface::default()
            };
            if fields.handle != 0 {
                fields.offset = (*dst).offset;
                fields.pitch = (*dst).pitch;
                fields.len = (*dst).len;
                fields.bpp = (*dst).bpp;
                fields.va = (*dst).va;
            }
            fields
        }
    }

    /// # Safety
    /// Supply a validated render target. Both plane layout fields must be
    /// initialized, even for a single plane, as required by target_key.
    pub(super) unsafe fn target(dst: *const Self) -> Target {
        // SAFETY: Only the target identity fields are inspected.
        unsafe {
            Target {
                handle: (*dst).reference.handle,
                va: (*dst).va,
                offset: (*dst).offset,
                width: (*dst).width,
                height: (*dst).height,
                pitch: (*dst).pitch,
                format: (*dst).fmt,
                alpha_offset: (*dst).alpha_offset,
                alpha_pitch: (*dst).alpha_pitch,
            }
        }
    }
}

impl ClientDraw {
    /// # Safety
    /// Enter without g_lock with the live, nonempty clear destination.
    /// Retain its BOs through GPU completion. The quad lends six vertices
    /// through the synchronous draw only.
    pub(super) unsafe fn clear(
        ops: &DrawOps<'_>,
        conn: u32,
        dst: *const Source,
        quad: &Quad,
    ) -> bool {
        let mut storage = MaybeUninit::<Self>::zeroed();
        let draw = storage.as_mut_ptr();
        // SAFETY: The raw copy preserves any uninitialized destination fields.
        // Zero selects the color operation and no blending. The frame remains
        // partially initialized and is read only through individual fields.
        unsafe {
            dst.copy_to_nonoverlapping(&raw mut (*draw).dst, 1);
            (*draw).write_mask = 15;
            (*draw).clip_x1 = (*dst).width as i32;
            (*draw).clip_y1 = (*dst).height as i32;
            (*draw).verts = core::ptr::from_ref(quad).cast();
            (*draw).count = 6;
            super::submit(ops, conn, draw.cast(), core::ptr::null_mut()) != 0
        }
    }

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

    /// # Safety
    /// Call only after nonempty vertex emission. Keep the native draw,
    /// texture matrices and selected program blocks live and immutable for
    /// the stage borrow. Scalars must be initialized for their active uses.
    pub(super) unsafe fn parameters<'a>(
        draw: Draw,
        stages: &'a Stages,
        raster: &Raster,
        bound: &Bound,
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
                    pitch: bound.pitch[slot],
                    alpha_off: bound.alpha_offset[slot],
                    alpha_pitch: bound.alpha_pitch[slot],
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
