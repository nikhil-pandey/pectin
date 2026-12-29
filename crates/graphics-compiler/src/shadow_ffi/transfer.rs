//! Locked raster-to-UIF texture copies for immediate and deferred sampling.
//! Translated from graphics/compiler/mfcs.c::tfu_fill_shadow_locked at 28024b1.

use crate::render::draw::trace_size;
use crate::shadow::Transfers;
use core::ffi::c_char;
use core::mem::offset_of;
use pectin_graphics_layout::image::Miptree;
use pectin_graphics_layout::transfer::{
    Buffer, SubmitTfu, Surface, miptree_surface, raster_surface, transfer,
};
use pectin_graphics_v3d::compiler as v3d;
use std::io::Write;

#[repr(C)]
pub(super) struct Projection {
    destination: *const Surface,
    tree: *const Miptree,
    offsets: *const u32,
    pitches: *const u32,
    receipts: *mut u64,
    error: *mut c_char,
    capacity: usize,
    width: u32,
    height: u32,
    format: u32,
    levels: u32,
}

#[repr(u8)]
enum Failure {
    Sync,
    Level,
    Base,
}

#[repr(C)]
pub(super) struct Ops {
    sync: unsafe extern "C" fn(*const Buffer) -> bool,
    submit: unsafe extern "C" fn(&SubmitTfu, bool) -> u64,
    report: unsafe extern "C" fn(&Projection, Failure, u32, u32, u32),
}

const _: () = {
    assert!(size_of::<Projection>() == 72 && align_of::<Projection>() == 8);
    assert!(offset_of!(Projection, destination) == 0 && offset_of!(Projection, tree) == 8);
    assert!(offset_of!(Projection, offsets) == 16 && offset_of!(Projection, pitches) == 24);
    assert!(offset_of!(Projection, receipts) == 32 && offset_of!(Projection, error) == 40);
    assert!(offset_of!(Projection, capacity) == 48 && offset_of!(Projection, width) == 56);
    assert!(offset_of!(Projection, height) == 60 && offset_of!(Projection, format) == 64);
    assert!(offset_of!(Projection, levels) == 68);
    assert!(size_of::<Ops>() == 24 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, sync) == 0 && offset_of!(Ops, submit) == 8);
    assert!(offset_of!(Ops, report) == 16);
};

impl Projection {
    fn trace(&self, offset: u32, handle: u32, clean: bool) {
        // Match mf_perf_trace's second flag check before formatting.
        if v3d::tracing() {
            let mut event = [0; 159];
            let mut dst = &mut event[..];
            let _ = write!(
                dst,
                "S{handle}.{offset}/f{}/{}x{}/l{}/c{}",
                self.format,
                self.width,
                self.height,
                self.levels,
                u8::from(clean)
            );
            let len = 159 - dst.len();
            v3d::append_trace(&event[..len]);
        }
    }

    /// # Safety
    /// Hold the compiler lock with both surfaces and BOs live. Supply a
    /// validated chain (at most 15 levels) and initialized offsets and
    /// pitches for the selected levels. Queued copies lend exclusive
    /// receipt slots indexed by level. The diagnostic output is separate.
    /// Synchronous callbacks may not retain the submission or metadata.
    pub(super) unsafe fn run(&self, ops: &Ops, source: &Surface, mask: u32) -> bool {
        if v3d::tracing() && trace_size(self.width, self.height) {
            // SAFETY: The locked copy retains its source BO during tracing.
            unsafe { self.trace(source.offset, (*source.bo).handle, (*source.bo).no_sync) };
        }
        let start = v3d::now_ns();
        // SAFETY: Read the current source flag after any pending waits.
        let clean = unsafe { (*source.bo).no_sync };
        let plan = Transfers::plan(self.levels, mask, clean);
        let ok = plan.execute(
            || {
                // SAFETY: The backend syncs the retained source once.
                if unsafe { (ops.sync)(source.bo) } {
                    return true;
                }
                // SAFETY: The original diagnostic buffer remains writable.
                unsafe { (ops.report)(self, Failure::Sync, 0, self.width, self.height) };
                false
            },
            // SAFETY: The plan selects only initialized levels of this
            // pinned copy. Each submit returns before the next callback.
            |level, chain| unsafe { self.submit(ops, source, level, chain) },
        );
        v3d::record_shadow_tfu(v3d::now_ns().wrapping_sub(start));
        ok
    }

    /// # Safety
    /// The locked transfer satisfies run's contract. For a chain, level
    /// is a selected index in the tree, layout and optional receipt array.
    unsafe fn submit(&self, ops: &Ops, source: &Surface, level: u32, chain: bool) -> bool {
        // SAFETY: A new allocation or retained entry owns this surface.
        let destination = unsafe { &*self.destination };
        let (src, dst) = if chain {
            // SAFETY: A chain retains a complete initialized mip tree.
            let tree = unsafe { &*self.tree };
            let Some(dst) = miptree_surface(tree, destination.bo, 0, level, destination.format)
            else {
                // SAFETY: Rejected native surface construction produced a
                // zero-sized destination. Report it without reading a BO.
                unsafe { (ops.report)(self, Failure::Level, level, 0, 0) };
                return false;
            };
            let index = level as usize;
            // SAFETY: Only selected levels require a raster offset and pitch.
            let (offset, pitch) = unsafe { (*self.offsets.add(index), *self.pitches.add(index)) };
            let src = raster_surface(
                source.bo,
                offset,
                dst.width,
                dst.height,
                pitch,
                source.format,
            );
            (src, dst)
        } else {
            (*source, *destination)
        };
        // SAFETY: Surface construction preserves the two stable BO pointers.
        // Read-only metadata borrows end before counters or submission.
        let buffers = unsafe { src.bo.as_ref().zip(dst.bo.as_ref()) };
        let encoded = buffers.and_then(|(input, output)| transfer(&src, &dst, input, output));
        if let Some(mut tfu) = encoded {
            tfu.record_sync(v3d::record_sync);
            // A mip chain has already synchronized the source once.
            if chain && tfu.submit.bo_handles[1] != 0 {
                tfu.submit.bo_pre_nosync_mask |= 1 << 1;
            }
            let queued = !self.receipts.is_null();
            // SAFETY: The native backend copies this complete request.
            let receipt = unsafe { (ops.submit)(&tfu.submit, queued) };
            if queued {
                // SAFETY: Store even a zero receipt from a failed submission.
                // Rejected encodings leave the slot untouched.
                unsafe { self.receipts.add(level as usize).write(receipt) };
            }
            if receipt != 0 {
                return true;
            }
        }
        let (kind, width, height) = if chain {
            (Failure::Level, dst.width, dst.height)
        } else {
            (Failure::Base, self.width, self.height)
        };
        // SAFETY: Report the first failure before recording elapsed time.
        unsafe { (ops.report)(self, kind, level, width, height) };
        false
    }
}
