//! Completion and storage dependencies of submitted Metal passes.
//! The compiler lock spans each operation. Native code owns pass storage
//! and atomic publication. Rust V3D waits and finishes cache maintenance.

use super::{Access, Binding};

const PART_FAILED: u64 = u64::MAX;
const FAULT_OTHER: u64 = 4;

// MTLCommandBufferError and the diagnostic used for both display and render jobs.
// The native adapter checks the PectinJobFault values against jobs.h.
pub(crate) fn metal_error(fault: u32) -> (core::ffi::c_long, &'static core::ffi::CStr) {
    match fault {
        1 => (2, c"the GPU did not finish the work in time"),
        2 => (3, c"the GPU accessed memory that is not mapped"),
        3 => (8, c"the GPU ran out of memory for binning"),
        _ => (1, c"the GPU reported an error"),
    }
}

#[repr(u8)]
pub(crate) enum Step {
    ClearFault,
    FinishCopies,
    LoadReceipt,
    SubmitShared,
    FinishRender,
    MarkStore,
    InvalidateTargets,
    ReadFault,
    FailTicket,
    Dequeue,
}

// The compositor can publish a receipt under a different lock. Both
// queries must acquire the published value, even after forcing submission.
pub(crate) fn receipt(mut perform: impl FnMut(Step, u64) -> u64) -> u64 {
    let first = perform(Step::LoadReceipt, 0);
    if first != 0 {
        return first;
    }
    perform(Step::SubmitShared, 0);
    match perform(Step::LoadReceipt, 0) {
        0 => PART_FAILED,
        published => published,
    }
}

pub(crate) fn retire(mut perform: impl FnMut(Step, u64) -> u64) -> u64 {
    use Step::*;
    perform(ClearFault, 0);
    let copied = perform(FinishCopies, 0) != 0;
    let sequence = receipt(&mut perform);
    // Even a failed texture copy must wait for an accepted render job
    // before its pass can be released.
    let rendered = sequence != PART_FAILED && perform(FinishRender, sequence) != 0;
    let ok = copied && rendered;
    perform(MarkStore, u64::from(ok));
    if !ok {
        perform(InvalidateTargets, 0);
        let fault = perform(ReadFault, 0);
        perform(FailTicket, if fault == 0 { FAULT_OTHER } else { fault });
    }
    // Publish any failure before the last outstanding job disappears.
    perform(Dequeue, 0);
    sequence
}

pub(crate) fn copies(
    receipts: &mut [u64],
    levels: u32,
    mut wait: impl FnMut(u64) -> bool,
    mut invalidate: impl FnMut(),
) -> bool {
    let mut ok = true;
    for sequence in receipts.iter_mut().take(levels as usize) {
        if *sequence != 0 && !wait(*sequence) {
            invalidate();
            ok = false;
        }
        *sequence = 0;
    }
    ok
}

impl Access {
    // Find the newest conflict, then retire the queue in submission order
    // through that pass. A shared read can still hide an earlier writer.
    pub(crate) fn wait(
        self,
        pending: u32,
        mut output: impl FnMut(u32) -> u32,
        mut conflicts: impl FnMut(u32, Self) -> bool,
        mut retire: impl FnMut(),
    ) {
        if self.handle == 0 && self.surface_id == 0 {
            return;
        }
        for index in (0..pending).rev() {
            if (self.surface_id != 0 && self.surface_id == output(index)) || conflicts(index, self)
            {
                for _ in 0..=index {
                    retire();
                }
                return;
            }
        }
    }

    pub(crate) fn idle(
        handle: u32,
        pending: u32,
        mut conflicts: impl FnMut(u32, Self) -> bool,
    ) -> bool {
        let access = Self {
            handle,
            offset: 0,
            surface_id: 0,
            shared_read: false,
        };
        handle == 0 || !(0..pending).any(|index| conflicts(index, access))
    }
}

// Rendering is ordered, but the next geometry step can overlap it.
// Recheck client storage before binning or a CPU sync, then wait for
// any queued writer before exposing the buffer to geometry.
#[repr(C)]
pub(crate) struct InputWait {
    pub(crate) access: Access,
    pub(crate) writer: bool,
}

const _: () = {
    assert!(size_of::<InputWait>() == 20 && align_of::<InputWait>() == 4);
    assert!(core::mem::offset_of!(InputWait, access) == 0);
    assert!(core::mem::offset_of!(InputWait, writer) == 16);
};

impl Binding {
    pub(crate) fn input_wait(&self) -> Option<InputWait> {
        (self.binning || !self.no_sync).then_some(InputWait {
            access: Access {
                handle: self.handle,
                offset: self.offset,
                surface_id: self.surface_id,
                shared_read: self.shared_read,
            },
            writer: self.binning,
        })
    }
}
