//! Locked raster-to-UIF texture copies for immediate and deferred sampling.
//! Translated from graphics/compiler/mfcs.c::tfu_fill_shadow_locked at 28024b1.

use crate::render::draw::{trace, trace_size};
use crate::shadow::Transfers;
use core::ffi::c_char;
use pectin_graphics_layout::image::{MAX_LEVELS, Miptree};
use pectin_graphics_layout::transfer::{Surface, miptree_surface, raster_surface, transfer};
use pectin_graphics_v3d::compiler as v3d;
use std::io::Write;

pub(super) struct Projection<'a> {
    pub(super) destination: &'a Surface,
    pub(super) tree: &'a Miptree,
    pub(super) offsets: &'a [u32; MAX_LEVELS],
    pub(super) pitches: &'a [u32; MAX_LEVELS],
    pub(super) error: *mut c_char,
    pub(super) capacity: usize,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) format: u32,
    pub(super) levels: u32,
}

impl Projection<'_> {
    fn trace(&self, offset: u32, handle: u32, clean: bool) {
        trace(|dst| {
            write!(
                dst,
                "S{handle}.{offset}/f{}/{}x{}/l{}/c{}",
                self.format,
                self.width,
                self.height,
                self.levels,
                u8::from(clean)
            )
        });
    }

    /// # Safety
    /// Hold the compiler lock with both surfaces and BOs live. Supply a
    /// validated chain (at most 15 levels) and initialized offsets and
    /// pitches for the selected levels. Queued copies lend exclusive
    /// receipt slots indexed by level. The diagnostic output is separate.
    /// Synchronous callbacks may not retain the submission or metadata.
    pub(super) unsafe fn run(
        &self,
        queue: &v3d::RenderQueue,
        source: &Surface,
        mask: u32,
        mut receipts: Option<&mut [u64; MAX_LEVELS]>,
    ) -> bool {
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
                if unsafe { queue.sync(source.bo) } {
                    return true;
                }
                // SAFETY: The original diagnostic buffer remains writable.
                unsafe {
                    crate::pass_ffi::report(
                        self.error.cast(),
                        self.capacity,
                        format_args!(
                            "mip chain source cache sync failed ({}x{}, format {})",
                            self.width, self.height, self.format
                        ),
                    )
                };
                false
            },
            // SAFETY: The plan selects only initialized levels of this
            // pinned copy. Each submit returns before the next callback.
            |level, chain| unsafe {
                self.submit(queue, source, level, chain, receipts.as_deref_mut())
            },
        );
        v3d::record_shadow_tfu(v3d::now_ns().wrapping_sub(start));
        ok
    }

    /// # Safety
    /// The locked transfer satisfies run's contract. For a chain, level
    /// is a selected index in the tree, layout and optional receipt array.
    unsafe fn submit(
        &self,
        queue: &v3d::RenderQueue,
        source: &Surface,
        level: u32,
        chain: bool,
        receipts: Option<&mut [u64; MAX_LEVELS]>,
    ) -> bool {
        let destination = self.destination;
        let (src, dst) = if chain {
            let Some(dst) =
                miptree_surface(self.tree, destination.bo, 0, level, destination.format)
            else {
                // SAFETY: Rejected native surface construction produced a
                // zero-sized destination. Report it without reading a BO.
                unsafe { self.report_level(level, 0, 0) };
                return false;
            };
            let index = level as usize;
            let (offset, pitch) = (self.offsets[index], self.pitches[index]);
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
            // SAFETY: The native backend copies this complete request.
            let receipt = unsafe { queue.transfer(&tfu.submit, receipts.is_some()) };
            if let Some(receipts) = receipts {
                // Store even a zero receipt from a failed submission.
                // Rejected encodings leave the slot untouched.
                receipts[level as usize] = receipt;
            }
            if receipt != 0 {
                return true;
            }
        }
        // SAFETY: Report the first failure before recording elapsed time.
        // The diagnostic buffer stays disjoint from both surfaces.
        unsafe {
            if chain {
                self.report_level(level, dst.width, dst.height);
            } else {
                crate::pass_ffi::report(
                    self.error.cast(),
                    self.capacity,
                    format_args!(
                        "texture copy for sampling failed ({}x{}, format {})",
                        self.width, self.height, self.format
                    ),
                );
            }
        }
        false
    }

    /// # Safety
    /// Lend the diagnostic span as for run, even for an invalid mip layout.
    unsafe fn report_level(&self, level: u32, width: u32, height: u32) {
        // SAFETY: The caller retains the original buffer through reporting.
        unsafe {
            crate::pass_ffi::report(
                self.error.cast(),
                self.capacity,
                format_args!(
                    "mip level {level} copy for sampling failed ({width}x{height}, format {})",
                    self.format
                ),
            );
        }
    }
}
