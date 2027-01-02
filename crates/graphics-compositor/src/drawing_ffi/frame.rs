//! Projections after validation. Keep unused words opaque through parameter
//! emission and never retain native client pointers beyond the draw.

use super::descriptor::{ClientDraw, Source};
use super::{Draw, DrawOps};
use crate::geometry::{BlurSource, MAX_TRIANGLES, Rect};
use crate::geometry_ffi::CoverageInputs;
use crate::stage;
use crate::validation::presentation::Quad;
use core::mem::MaybeUninit;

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
}

impl super::inputs::Inputs {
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
