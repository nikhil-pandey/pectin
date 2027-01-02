//! Active job fields shared by draw and scanout admission.
#![allow(
    unsafe_code,
    reason = "read the native job controls and its initialized BO prefix"
)]

use crate::draw_plan::{self, Room};
use crate::storage::{Handle, StreamBuffers};
use core::ffi::c_void;

#[repr(C)]
pub(crate) struct ActiveJob {
    pub(crate) job: *mut c_void,
    pub(crate) buffers: *const Handle,
    pub(crate) count: *const u32,
    pub(crate) foreign: *const u32,
    pub(crate) second_store: *const bool,
    pub(crate) copy: *const bool,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<ActiveJob>() == 48 && align_of::<ActiveJob>() == 8);
    assert!(offset_of!(ActiveJob, job) == 0 && offset_of!(ActiveJob, buffers) == 8);
    assert!(offset_of!(ActiveJob, count) == 16 && offset_of!(ActiveJob, foreign) == 24);
    assert!(offset_of!(ActiveJob, second_store) == 32 && offset_of!(ActiveJob, copy) == 40);
};

impl ActiveJob {
    /// # Safety
    /// An active job must lend the initialized control fields and count BO
    /// pointers through the synchronous callbacks. The queries must leave
    /// these fields and the job's recording and streams unchanged.
    pub(crate) unsafe fn check<T>(
        &self,
        mut room: Room,
        streams: impl FnOnce() -> StreamBuffers,
        has_room: impl FnOnce(*const c_void, u32, u32) -> bool,
        check: impl FnOnce(&Room, &[Handle]) -> T,
    ) -> T {
        if !room.active {
            return check(&room, &[]);
        }
        // SAFETY: Active draw and scanout jobs own initialized streams and
        // controls. Both native queries are read-only and synchronous.
        unsafe {
            room.streams = streams();
            room.count = *self.count;
            room.foreign = *self.foreign;
            room.second_store = *self.second_store;
            room.copy = *self.copy;
            room.commands_fit = has_room(self.job, draw_plan::BCL_BYTES, draw_plan::INDIRECT_BYTES);
        }
        let buffers = if room.count == 0 {
            &[]
        } else {
            // SAFETY: The locked job lends exactly its initialized BO prefix.
            unsafe { core::slice::from_raw_parts(self.buffers, room.count as usize) }
        };
        check(&room, buffers)
    }
}
