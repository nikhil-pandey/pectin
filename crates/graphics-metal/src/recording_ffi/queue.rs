//! Intrusive command-buffer queue. Objective-C retains both objects on
//! enqueue. A pop hands both references back to the caller for completion.

use super::Object;
use crate::recording::{Action, Admission, Choice, Event, Scheduler};
use core::mem::offset_of;
use core::ptr;

#[repr(C)]
struct Entry {
    next: *mut Entry,
    buffer: Object,
    ready: bool,
}

#[repr(C)]
struct Queue {
    head: *mut Entry,
    tail: *mut Entry,
    scheduler: Scheduler,
}

#[repr(C)]
struct Decision {
    buffer: Object,
    action: Action,
}

const _: () = {
    assert!(size_of::<Entry>() == 24 && align_of::<Entry>() == 8);
    assert!(offset_of!(Entry, next) == 0 && offset_of!(Entry, buffer) == 8);
    assert!(offset_of!(Entry, ready) == 16);
    assert!(size_of::<Queue>() == 24 && align_of::<Queue>() == 8);
    assert!(offset_of!(Queue, head) == 0 && offset_of!(Queue, tail) == 8);
    assert!(offset_of!(Queue, scheduler) == 16);
    assert!(size_of::<Decision>() == 16 && align_of::<Decision>() == 8);
    assert!(offset_of!(Decision, buffer) == 0 && offset_of!(Decision, action) == 8);
};

/// # Safety
/// Under the queue lock, supply a fresh, zeroed entry in the retained
/// command buffer. Keep every entry stationary and live until removal.
// SAFETY: The enqueuing thread supplies a unique buffer and its embedded entry.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_queue_push(queue: &mut Queue, entry: *mut Entry, buffer: Object) {
    // SAFETY: Both links belong to this locked queue. The new entry is
    // disjoint from the prior tail and has no successor.
    unsafe {
        (*entry).buffer = buffer;
        if queue.tail.is_null() {
            queue.head = entry;
        } else {
            (*queue.tail).next = entry;
        }
    }
    queue.tail = entry;
}

/// # Safety
/// Remove only the locked queue's first buffer. The caller keeps the
/// queue and the detached buffer alive for the rest of completion.
// SAFETY: Both immediate and deferred completion detach before publishing status.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_queue_pop(queue: &mut Queue, entry: &mut Entry) {
    queue.head = entry.next;
    if queue.head.is_null() {
        queue.tail = ptr::null_mut();
    }
    entry.next = ptr::null_mut();
    entry.buffer = ptr::null_mut();
}

/// # Safety
/// First pass no queue or entry. On Inspect, lend the locked queue, the
/// buffer's entry and the current count of deferred buffers together.
// SAFETY: The producer inspects links only when this operation needs them.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_admit(
    admission: Admission,
    queue: Option<&Queue>,
    entry: Option<&Entry>,
    deferring: i32,
) -> Choice {
    let first = queue.zip(entry).map(|(queue, entry)| {
        if entry.buffer.is_null() {
            queue.head.is_null() && deferring <= 0
        } else {
            ptr::eq(queue.head, entry)
        }
    });
    admission.decide(first)
}

/// # Safety
/// Hold the queue lock. Only the active runner may scan or report a stall.
/// The queue retains its head until that runner detaches it. A ready buffer
/// stays immutable to producers through completion.
// SAFETY: The native driver performs each transition inside one lock interval.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_schedule(
    queue: &mut Queue,
    event: Event,
    asynchronous: bool,
) -> Decision {
    let action = queue.scheduler.step(event, asynchronous);
    let mut buffer = ptr::null_mut();
    if matches!(action, Action::Inspect) && !queue.head.is_null() {
        // SAFETY: The head is live and readiness is published under this lock.
        let head = unsafe { &*queue.head };
        if head.ready {
            buffer = head.buffer;
        }
    }
    Decision { buffer, action }
}
