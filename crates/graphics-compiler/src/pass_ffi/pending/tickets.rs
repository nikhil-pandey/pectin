//! Objective-C command buffers retain one ticket through the last outstanding
//! render. Publish a failure before dropping the corresponding reference.
//! Queue slots stay under the compiler lock. Their count also has unlocked
//! readers which skip the lock when there is no work.

use super::{Pending, Record, startup};
use crate::resources::Access;
use core::ffi::{c_int, c_void};
use core::mem::offset_of;
use core::sync::atomic::{
    AtomicPtr, AtomicU32,
    Ordering::{Acquire, Relaxed, Release, SeqCst},
};

// One pool remains available to record the next pass. Only the compiler
// lock grants access to a published pointer. The independent count also
// serves as a fast check before taking the lock for a storage wait.
pub(in crate::pass_ffi) static SLOTS: [AtomicPtr<Record>; 15] =
    [const { AtomicPtr::new(core::ptr::null_mut()) }; 15];
pub(in crate::pass_ffi) static COUNT: AtomicU32 = AtomicU32::new(0);

#[repr(C)]
#[derive(Default)]
pub(crate) struct Ticket {
    pub(crate) outstanding: AtomicU32,
    pub(crate) failed: AtomicU32,
    pub(crate) fault: AtomicU32,
}

const _: () = {
    assert!(size_of::<Ticket>() == 12 && align_of::<Ticket>() == 4);
    assert!(offset_of!(Ticket, outstanding) == 0);
    assert!(offset_of!(Ticket, failed) == 4 && offset_of!(Ticket, fault) == 8);
};

impl Ticket {
    pub(super) fn fail(&self, fault: u32) {
        let _ = self.fault.compare_exchange(0, fault, Relaxed, Relaxed);
        self.failed.store(1, Release);
    }
}

impl Pending<'_> {
    /// # Safety
    /// The recording has a live ticket, an active IOKit client and a
    /// reserved queue slot. Retain the entire pass through retirement.
    pub(in crate::pass_ffi) unsafe fn publish(self, pass: *mut Record) {
        // SAFETY: Only this lock holder can add to the active prefix.
        // A nonempty count publishes a complete slot and ticket reference.
        unsafe {
            (*(*pass).ticket).outstanding.fetch_add(1, Release);
            SLOTS[self.count() as usize].store(pass, Relaxed);
            COUNT.fetch_add(1, SeqCst);
            self.queue().add_render();
        }
    }

    /// # Safety
    /// The pass is the front of the nonempty locked queue and all device
    /// accesses have finished. Keep it live until its ticket is updated.
    pub(super) unsafe fn dequeue(self, pass: *mut Record) {
        let remaining = COUNT.fetch_sub(1, SeqCst) - 1;
        // SAFETY: The queue remains exclusive even after publishing the
        // smaller count. The client and ticket stay live until the last step.
        unsafe {
            for index in 0..remaining as usize {
                SLOTS[index].store(SLOTS[index + 1].load(Relaxed), Relaxed);
            }
            self.queue().remove_render();
            (*(*pass).ticket).outstanding.fetch_sub(1, Release);
        }
    }
}

pub(crate) fn count() -> u32 {
    COUNT.load(SeqCst)
}

/// # Safety
/// Lend an open pass exclusively. Keep any supplied ticket live until
/// the last queued pass completes and access it atomically.
pub(crate) unsafe fn enqueue(pass: *mut c_void, ticket: *const Ticket) {
    // SAFETY: The recording thread owns the slot before pass publication.
    unsafe { (*pass.cast::<Record>()).ticket = ticket };
}

// SAFETY: Metal supplies the recording and command buffer ticket from mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_enqueue(pass: *mut c_void, ticket: *const Ticket) {
    // SAFETY: The command buffer retains the ticket through mfrp_finish.
    unsafe { enqueue(pass, ticket) };
}

fn locked<T>(work: impl FnOnce(Pending<'_>) -> T) -> T {
    // SAFETY: These external waits enter without the compiler lock and
    // complete synchronously. Earlier jobs may retire under that lock.
    unsafe { startup::locked(|state| work(Pending::locked(state.pending))) }
}

pub(crate) fn finish(ticket: &Ticket) -> bool {
    if ticket.outstanding.load(Acquire) != 0 {
        locked(|pending| {
            while pending.count() != 0 && ticket.outstanding.load(Relaxed) != 0 {
                pending.retire();
            }
        });
    }
    ticket.failed.load(Acquire) == 0
}

// SAFETY: mfcs.h lends a live ticket with all render passes published.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_finish(ticket: &Ticket) -> c_int {
    finish(ticket).into()
}

pub(crate) fn desktop_barrier() {
    if count() != 0 {
        locked(|pending| pending.drain());
    }
}

// SAFETY: Metal enters this parameterless barrier without the compiler lock.
#[unsafe(no_mangle)]
extern "C" fn mfrp_desktop_barrier() {
    desktop_barrier();
}

fn wait(access: Access) {
    if count() != 0 {
        locked(|pending| pending.wait(access));
    }
}

pub(crate) fn wait_resource(handle: u32) {
    if handle != 0 {
        wait(Access {
            handle,
            offset: 0,
            surface_id: 0,
            shared_read: false,
        });
    }
}

// SAFETY: This is the uint32_t handle entry declared by mfcs.h.
#[unsafe(no_mangle)]
extern "C" fn mfrp_wait_resource(handle: u32) {
    wait_resource(handle);
}

// SAFETY: The native query in mfcs.h returns an int containing zero or one.
#[unsafe(no_mangle)]
extern "C" fn mfrp_resource_idle(handle: u32) -> c_int {
    if handle == 0 || count() == 0 {
        return 1;
    }
    locked(|pending| {
        Access::idle(handle, pending.count(), |index, access| {
            pending.conflicts(index, access)
        })
    })
    .into()
}

pub(crate) fn wait_surface(handle: u32, surface_id: u32) {
    wait(Access {
        handle,
        offset: 0,
        surface_id,
        shared_read: false,
    });
}

// SAFETY: mfcs.h permits a surface ID identifying several different handles.
#[unsafe(no_mangle)]
extern "C" fn mfrp_wait_surface(handle: u32, surface_id: u32) {
    wait_surface(handle, surface_id);
}

pub(crate) fn wait_writes(handle: u32, offset: u32) {
    if handle != 0 {
        wait(Access {
            handle,
            offset,
            surface_id: 0,
            shared_read: true,
        });
    }
}

// SAFETY: mfcs.h supplies a handle and the buffer's GPU address.
#[unsafe(no_mangle)]
extern "C" fn mfrp_wait_writes(handle: u32, offset: u32) {
    wait_writes(handle, offset);
}
