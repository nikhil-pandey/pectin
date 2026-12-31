//! Synchronous admin queue access. The cursor is ordinary host memory.
//! Native code owns the DMA slots, interrupt wait and both doorbells.

use crate::queue::{AdminPort, AdminQueue, AdminRequest, Clock, Command, Cursor, Outcome, Reply};
use core::ffi::c_void;
use core::mem::offset_of;

#[repr(C)]
pub(super) struct Admin {
    context: *mut c_void,
    cursor: *mut Cursor,
    depth: u32,
    stride: u32,
    id: u16,
    store: unsafe extern "C" fn(*mut c_void, u16, &Command),
    ring: unsafe extern "C" fn(*mut c_void, u32, u16),
    wait: unsafe extern "C" fn(*mut c_void, u16, bool, u64) -> Reply,
    failed: unsafe extern "C" fn(*mut c_void, bool),
    clock: super::Clock,
    timeout_us: u64,
}

const _: () = {
    assert!(size_of::<AdminRequest>() == 4 && align_of::<AdminRequest>() == 4);
    assert!(AdminRequest::Controller as u32 == 0 && AdminRequest::FirstNamespace as u32 == 1);
    assert!(AdminRequest::Health as u32 == 2 && AdminRequest::EnableCache as u32 == 3);
    assert!(AdminRequest::DisableCache as u32 == 4 && AdminRequest::ReadCache as u32 == 5);
    assert!(size_of::<Admin>() == 88 && align_of::<Admin>() == 8);
    assert!(offset_of!(Admin, context) == 0 && offset_of!(Admin, cursor) == 8);
    assert!(offset_of!(Admin, depth) == 16 && offset_of!(Admin, stride) == 20);
    assert!(offset_of!(Admin, id) == 24 && offset_of!(Admin, store) == 32);
    assert!(offset_of!(Admin, ring) == 40 && offset_of!(Admin, wait) == 48);
    assert!(offset_of!(Admin, failed) == 56 && offset_of!(Admin, clock) == 64);
    assert!(offset_of!(Admin, timeout_us) == 80);
    assert!(size_of::<Reply>() == 12 && align_of::<Reply>() == 4);
    assert!(offset_of!(Reply, value) == 0 && offset_of!(Reply, id) == 4);
    assert!(offset_of!(Reply, status) == 6 && offset_of!(Reply, present) == 8);
};

impl Admin {
    pub(super) fn execute(&self, command: &mut Command, output: impl FnOnce(u32)) -> Outcome {
        let queue = AdminQueue {
            depth: self.depth,
            stride: self.stride,
            id: self.id,
        };
        // SAFETY: The controller owner serializes admin commands. The
        // initialized cursor is copied before invoking any native callback.
        let cursor = unsafe { self.cursor.read() };
        queue.execute(self, cursor, command, output)
    }
}

impl AdminPort for Admin {
    fn store(&self, slot: u16, next: u16, command: &Command) {
        // SAFETY: Publish the next tag before the native copy to this
        // unsubmitted slot. The callback retains no command reference.
        unsafe {
            (*self.cursor).next = next;
            (self.store)(self.context, slot, command);
        }
    }

    fn submit(&self, offset: u32, tail: u16) {
        // SAFETY: The preceding store issued the DMA write barrier. The
        // exclusive cursor advances before handing the slot to the controller.
        unsafe {
            (*self.cursor).tail = tail;
            (self.ring)(self.context, offset, tail);
        }
    }

    fn wait(&self, slot: u16, phase: bool) -> Reply {
        let deadline = self.clock.deadline(self.timeout_us);
        self.clock
            .wait_until(deadline, |_| {
                // SAFETY: Native code checks the phase around a single interrupt wait.
                // Only fields copied behind the load barriers cross this boundary.
                let reply = unsafe { (self.wait)(self.context, slot, phase, deadline) };
                reply.present.then_some(reply)
            })
            .unwrap_or_default()
    }

    fn acknowledge(&self, offset: u32, head: u16, phase: Option<bool>) {
        // SAFETY: Publish the new head and any phase change before the
        // controller may reuse the completion slot. No DMA borrow remains.
        unsafe {
            (*self.cursor).head = head;
            if let Some(phase) = phase {
                (*self.cursor).phase = phase;
            }
            (self.ring)(self.context, offset, head);
        }
    }

    fn failed(&self, lost: bool) {
        // SAFETY: The native owner still holds the driver and its error state.
        unsafe { (self.failed)(self.context, lost) };
    }
}

/// # Safety
/// The native owner exclusively lends the initialized admin cursor, live
/// queue mappings and matching geometry through this synchronous command.
/// Callbacks must not unwind, retain arguments or re-enter the admin queue.
/// Pass a native request variant and a disjoint result word or null.
/// For Identify and Health, retain the controller's prepared scratch page
/// at the given physical address through DMA completion.
// SAFETY: Sole standalone entry for the native admin port in nvme.hpp.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_nvme_admin(
    admin: &Admin,
    request: AdminRequest,
    physical: u64,
    output: *mut u32,
) -> Outcome {
    admin.execute(&mut request.command(physical), |value| {
        if !output.is_null() {
            // SAFETY: The optional word stays writable until this call returns.
            unsafe { output.write(value) };
        }
    })
}
