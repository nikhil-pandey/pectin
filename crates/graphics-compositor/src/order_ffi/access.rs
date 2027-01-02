//! Read the active BO prefix while a job is open or parked.
#![allow(
    unsafe_code,
    reason = "project initialized BO fields from a locked native job"
)]

#[cfg(test)]
#[path = "access/tests.rs"]
mod tests;

use crate::batch::SurfaceRef;
use crate::order::{self, Raster};
use crate::storage::Buffer;
use core::ffi::c_void;

#[repr(C)]
pub(super) struct Buffers {
    pub(super) home: *const u8,
    pub(super) batch: *const u8,
    pub(super) size: usize,
    pub(super) buffers: *const *const Buffer,
    pub(super) count: u32,
    pub(super) twin: u32,
    pub(super) target: SurfaceRef,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Buffers>() == 48 && align_of::<Buffers>() == 8);
    assert!(offset_of!(Buffers, home) == 0 && offset_of!(Buffers, batch) == 8);
    assert!(offset_of!(Buffers, size) == 16 && offset_of!(Buffers, buffers) == 24);
    assert!(offset_of!(Buffers, count) == 32 && offset_of!(Buffers, twin) == 36);
    assert!(offset_of!(Buffers, target) == 40);
};

// The external read list is needed only if a job can be parked or passed.
// A known read rectangle belongs exclusively to the first texture.
pub(super) struct Incoming<'a> {
    pub(super) dst: SurfaceRef,
    pub(super) reads: *const SurfaceRef,
    pub(super) nreads: u32,
    pub(super) area: Option<(&'a Raster, *const c_void)>,
}

impl Buffers {
    /// # Safety
    /// Keep the selected batch, the initialized BO pointers and the incoming
    /// read list live. Inline pointers in a parked job still refer to home.
    /// The overlap and trace callbacks must leave both batches unchanged.
    pub(super) unsafe fn passes(
        &self,
        target: Raster,
        incoming: &Incoming<'_>,
        touches: impl Fn(*const c_void) -> bool,
        trace: Option<impl FnOnce(u32, bool, bool, bool)>,
    ) -> bool {
        let dst = incoming.dst;
        let reads = if incoming.nreads == 0 {
            &[]
        } else {
            // SAFETY: The input list has nreads initialized SurfaceRef values.
            unsafe { core::slice::from_raw_parts(incoming.reads, incoming.nreads as usize) }
        };
        let reads_dst = || {
            if self.count == 0 {
                return false;
            }
            // SAFETY: Only the initialized prefix of the job's BO array is read.
            let list = unsafe { core::slice::from_raw_parts(self.buffers, self.count as usize) };
            let buffers = list.iter().map(|&bo| {
                let offset = bo.addr().wrapping_sub(self.home.addr());
                // Resolve inline storage using the copy's provenance. The job
                // can point to its target, twin, or a foreign texture wrapper.
                let resolved = if offset < self.size {
                    self.batch.wrapping_add(offset).cast::<Buffer>()
                } else {
                    bo
                };
                // SAFETY: Each entry points to a live, aligned mf_bo here.
                // Read only the initialized identity fields, never BO padding.
                let handle = unsafe { (*resolved).handle };
                let surface_id = if handle == self.target.handle {
                    0
                } else {
                    // SAFETY: Non-target BO wrappers carry an IOSurface ID or 0.
                    unsafe { (*resolved).surface_id }
                };
                SurfaceRef { handle, surface_id }
            });
            order::reads_buffer(self.target.handle, dst, buffers)
        };
        let untouched = || {
            incoming
                .area
                .is_some_and(|(raster, rect)| *raster == target && !touches(rect))
        };
        let trace = trace.map(|report| {
            move |writes, samples, untouched| {
                report(dst.handle, writes, samples, untouched);
            }
        });
        order::passes(
            self.target,
            self.twin,
            dst,
            reads,
            reads_dst,
            untouched,
            trace,
        )
    }
}
