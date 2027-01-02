//! Projections after validation. Keep unused words opaque through parameter
//! emission and never retain native client pointers beyond the draw.

use super::DrawOps;
use super::descriptor::{ClientDraw, Source};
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
}
