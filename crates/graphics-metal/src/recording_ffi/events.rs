//! The event lock protects one intrusive list of retained listeners.
//! Detach ready nodes under the lock. Objective-C resamples their values
//! and dispatches the notifications only after unlocking.

use super::Object;
use core::mem::offset_of;
use core::ptr;
use core::sync::atomic::{AtomicU64, Ordering};

#[repr(C)]
struct Listener {
    event: Object,
    at: u64,
    queue: Object,
    block: Object,
    callback: Option<unsafe extern "C" fn(Object, u64)>,
    context: Object,
    next: *mut Listener,
}

#[repr(u32)]
enum Watch {
    Stop,
    Retry,
    Wait,
}

const _: () = {
    assert!(size_of::<Listener>() == 56 && align_of::<Listener>() == 8);
    assert!(offset_of!(Listener, event) == 0 && offset_of!(Listener, at) == 8);
    assert!(offset_of!(Listener, queue) == 16 && offset_of!(Listener, block) == 24);
    assert!(offset_of!(Listener, callback) == 32 && offset_of!(Listener, context) == 40);
    assert!(offset_of!(Listener, next) == 48);
    assert!(size_of::<AtomicU64>() == 8 && align_of::<AtomicU64>() == 8);
    assert!(size_of::<Watch>() == 4 && Watch::Stop as u32 == 0);
    assert!(Watch::Retry as u32 == 1 && Watch::Wait as u32 == 2);
};

/// # Safety
/// Hold the native event lock. Transfer a fresh, initialized listener
/// owning its event and notification payload. Keep every node stationary
/// until detached. Mark a requested watcher active before unlocking.
// SAFETY: Both registration paths use the same locked list and watcher flag.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_listen(
    head: &mut *mut Listener,
    listener: *mut Listener,
    shared: bool,
    watching: bool,
) -> bool {
    // SAFETY: Only this call owns the unlinked node until publication.
    unsafe { (*listener).next = *head };
    *head = listener;
    shared && !watching
}

/// # Safety
/// Lend the complete list under the event lock and a live matching value
/// word aligned for atomic access. Writers use only 64-bit atomic updates.
/// The caller takes ownership of every detached node and its payload.
// SAFETY: The signaler or shared watcher pins the event and its mapped page.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_ready_listeners(
    head: &mut *mut Listener,
    event: Object,
    value: *mut u64,
) -> *mut Listener {
    // SAFETY: The supplied word is aligned and stays mapped through this scan.
    let value = unsafe { AtomicU64::from_ptr(value) };
    let mut link = head;
    let mut due = ptr::null_mut();
    while !link.is_null() {
        // SAFETY: The list is acyclic. The link points to a live node
        // distinct from its predecessor, and the lock excludes all edits.
        let node = unsafe { &mut **link };
        // Sample each matching event separately. A concurrent signal can
        // change the value during the scan, including lowering it.
        if node.event == event && value.load(Ordering::Acquire) >= node.at {
            // Registration prepends nodes. Prepend them again here to
            // restore registration order among the notifications due.
            let current = *link;
            *link = node.next;
            node.next = due;
            due = current;
        } else {
            link = &mut node.next;
        }
    }
    due
}

/// # Safety
/// Supply the live list and shared event under the lock. Clear the
/// watcher flag before unlocking when this returns Stop.
// SAFETY: The single watcher owns its event until the final locked scan.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_watch(
    mut head: *const Listener,
    event: Object,
    current: u64,
) -> Watch {
    let mut action = Watch::Stop;
    while !head.is_null() {
        // SAFETY: No node can move or detach while the watcher holds the lock.
        let node = unsafe { &*head };
        if node.event == event {
            if current >= node.at {
                return Watch::Retry;
            }
            action = Watch::Wait;
        }
        head = node.next;
    }
    action
}
