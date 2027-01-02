//! Completed job mappings, attachment relocations and submission ownership.

use super::pack::{commands, encode};
use super::render::{add_buffer, finish_submission};
use crate::abi::SubmitCl;
use crate::job::finish::Frame;
use crate::job::render::Job;
use crate::job::tile::TileList;

// Preserve graphics/flags.sh's single rounding on ARM64 and two roundings
// on Intel. The following addition of 0.5 is separate on both architectures.
#[cfg(target_arch = "aarch64")]
fn xr_scale(value: f64) -> f64 {
    use core::arch::aarch64::{vdup_n_f64, vfma_f64, vget_lane_f64};

    // SAFETY: The supported ARM64 hosts require NEON. This one-lane
    // operation lowers to the same scalar FMADD as the native expression.
    unsafe {
        let scaled = vfma_f64(vdup_n_f64(384.0), vdup_n_f64(value), vdup_n_f64(510.0));
        vget_lane_f64::<0>(scaled)
    }
}

#[cfg(not(target_arch = "aarch64"))]
fn xr_scale(value: f64) -> f64 {
    value * 510.0 + 384.0
}

/// A render pass owns its submission descriptor until the queue copies it.
/// The native owner of a pending pass retains the same mf_submit_cl layout.
#[cfg(not(test))]
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct RenderCommands(pub(crate) SubmitCl);

#[cfg(not(test))]
impl Default for RenderCommands {
    fn default() -> Self {
        // SAFETY: SubmitCl consists of integers, integer arrays and a bool.
        unsafe { core::mem::zeroed() }
    }
}

#[cfg(not(test))]
impl RenderCommands {
    /// # Safety
    /// Exclusively lend a stationary, initialized mf_job and its CPU-owned
    /// command mappings. Retain all buffers through GPU completion. A failed
    /// intermediate job does not write the output.
    pub unsafe fn finish(&mut self, job: *mut core::ffi::c_void, split: bool) -> bool {
        let job = job.cast::<Job>();
        // SAFETY: The caller exclusively lends the job for this encoding.
        unsafe { !(split && (*job).failed) && end(job, &mut self.0) }
    }
}

/// # Safety
/// Own the stationary initialized job and its writable command
/// mappings exclusively. Retain all its BOs through completion.
pub(crate) unsafe fn end(raw: *mut Job, submit: *mut SubmitCl) -> bool {
    // SAFETY: This output is independent of the input and zero is a valid
    // representation of every field, including on an encoding failure.
    unsafe { submit.write_bytes(0, 1) }
    // SAFETY: The caller is the sole owner of this initialized job.
    let job = unsafe { &mut *raw };
    if job.nrt as usize > job.rt.len()
        || job.layers > crate::job::setup::MAX_LAYERS
        || !matches!(job.tile_w, 8 | 16 | 32 | 64)
        || !matches!(job.tile_h, 8 | 16 | 32 | 64)
        || job.bcl_bo.is_null()
        || job.rcl_bo.is_null()
        || job.indirect_bo.is_null()
        || job.tile_alloc.is_null()
        || job.tile_state.is_null()
    {
        return false;
    }
    // SAFETY: The job retains the BOs acquired by setup.
    let (start, tile_base, indirect_base) = unsafe {
        (
            (*job.bcl_bo).offset,
            (*job.tile_alloc).offset,
            (*job.indirect_bo).offset,
        )
    };
    let mut end = start;
    if job.draw_count != 0 {
        // SAFETY: No CPU or GPU consumer accesses the BCL during recording.
        job.failed |= !unsafe { encode(&mut job.bcl, |cl| cl.flush()) };
        end = start.wrapping_add(job.bcl.offset());
    }

    // Resolve addresses in packet order. mfrp can attach a resolve BO
    // after setup, so store packets also contribute to the residency list.
    let mut tiles = TileList::new(job);
    for transfer in tiles.transfers() {
        let surface = *transfer.surface(job);
        if surface.bo.is_null() {
            return false;
        }
        // SAFETY: Every active transfer selects a retained job attachment.
        unsafe {
            add_buffer(job, surface.bo);
            transfer.address = (*surface.bo).offset.wrapping_add(surface.offset);
        }
    }

    // SAFETY: Both command mappings are writable, disjoint from this job
    // and each other, and inaccessible to the GPU until the later submit.
    let (Some(mut rcl), Some(mut indirect)) =
        (unsafe { (commands(&job.rcl), commands(&job.indirect)) })
    else {
        return false;
    };
    let frame = Frame {
        job,
        grid: job.grid(),
        tiles: &tiles,
        tile_base,
        indirect_base,
    };
    let rendered = frame.render(&mut rcl, &mut indirect, xr_scale);
    let (rcl_end, indirect_end) = (rcl.offset, indirect.offset);
    job.failed |= rcl.failed || indirect.failed;
    job.rcl.next = job.rcl.base.wrapping_add(rcl_end);
    job.indirect.next = job.indirect.base.wrapping_add(indirect_end);
    if job.failed {
        return false;
    }

    job.store_bounds = rendered.bounds;
    job.perf_st_emit = rendered.emitted;
    job.perf_st_grid = rendered.total;
    // SAFETY: Both command mapping borrows have ended and upload metadata
    // remains exclusive. The caller retains all BOs until completion.
    unsafe { finish_submission(job, &mut *submit, start, end) }
}

/// # Safety
/// Supply a live device with a synchronous CL backend and a complete command
/// list. Retain all BOs without conflicting CPU or GPU access until return.
#[cfg(not(test))]
pub(crate) unsafe fn submit(dev: *mut crate::abi::Device, submit: &SubmitCl) -> bool {
    // SAFETY: Read only immutable device fields and lend the submission
    // until the matching backend completes its cache maintenance.
    unsafe {
        let ops = &*(*dev).ops;
        let backend = (*dev).backend;
        match ops.builtin() {
            Some(builtin) => (builtin.submit_cl)(backend, submit),
            None => ops
                .submit_cl
                .is_some_and(|callback| callback(backend, submit)),
        }
    }
}
