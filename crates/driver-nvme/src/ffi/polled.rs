//! Native IOPolledInterface binding. No borrow of the live I/O queue cursor.
use super::request::Buffer;
use crate::io::Entry;
use crate::polled::{self, Admission, Poller, State};
use crate::queue::{Command, Consumed, Outcome};
use core::ffi::c_void;
use core::mem::offset_of;

#[repr(C)]
struct Port {
    context: *mut c_void,
    depth: u32,
    stride: u32,
    id: u16,
    next: unsafe extern "C" fn(*mut c_void) -> u16,
    store: unsafe extern "C" fn(*mut c_void, u16, &Command) -> u16,
    submit: unsafe extern "C" fn(*mut c_void, u32, u16),
    peek: unsafe extern "C" fn(*mut c_void) -> Entry,
    acknowledge: unsafe extern "C" fn(*mut c_void, u32, Consumed),
}

#[repr(C)]
struct PollResult {
    outcome: Outcome,
    complete: bool,
}

const _: () = {
    assert!(size_of::<State>() == 40 && align_of::<State>() == 8);
    assert!(offset_of!(State, offset) == 0 && offset_of!(State, lba) == 8);
    assert!(offset_of!(State, remaining) == 16 && offset_of!(State, done) == 24);
    assert!(offset_of!(State, chunk) == 32 && offset_of!(State, id) == 36);
    assert!(offset_of!(State, op) == 38);
    assert!(size_of::<Admission>() == 4 && align_of::<Admission>() == 4);
    assert!(size_of::<Port>() == 64 && align_of::<Port>() == 8);
    assert!(offset_of!(Port, context) == 0 && offset_of!(Port, depth) == 8);
    assert!(offset_of!(Port, stride) == 12 && offset_of!(Port, id) == 16);
    assert!(offset_of!(Port, next) == 24 && offset_of!(Port, store) == 32);
    assert!(offset_of!(Port, submit) == 40 && offset_of!(Port, peek) == 48);
    assert!(offset_of!(Port, acknowledge) == 56);
    assert!(size_of::<PollResult>() == 8 && align_of::<PollResult>() == 4);
    assert!(offset_of!(PollResult, outcome) == 0 && offset_of!(PollResult, complete) == 4);
};

impl polled::Port for Port {
    fn next(&self) -> u16 {
        // SAFETY: The paired port returns the current poller tag by value.
        unsafe { (self.next)(self.context) }
    }

    fn store(&self, next: u16, command: &Command) -> u16 {
        // SAFETY: Native code publishes the next tag and copies the private
        // command synchronously to the current SQ slot before the barrier.
        unsafe { (self.store)(self.context, next, command) }
    }

    fn submit(&self, offset: u32, tail: u16) {
        // SAFETY: The new tail is in range for this port's live queue.
        unsafe { (self.submit)(self.context, offset, tail) }
    }

    fn peek(&self) -> Entry {
        // SAFETY: Native code checks phase and copies the volatile fields
        // behind the load barriers before returning them by value.
        unsafe { (self.peek)(self.context) }
    }

    fn acknowledge(&self, offset: u32, consumed: Consumed) {
        // SAFETY: The port advances its own cursor and rings the CQ doorbell
        // only after the snapshot. No reference into the ring crosses the ABI.
        unsafe { (self.acknowledge)(self.context, offset, consumed) }
    }
}

/// # Safety
/// Lend a private, initialized output record for the duration of this call.
// SAFETY: start supplies a local record before selecting the native lock mode.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_nvme_polled_request(
    state: &mut State,
    op: u32,
    offset: u32,
    device_offset: u64,
    length: u64,
    mapped: u64,
    total: u64,
    sector: u32,
) -> Admission {
    match polled::admit(op, offset, device_offset, length, mapped, total, sector) {
        Ok(request) => {
            *state = request;
            Admission::Accepted
        }
        Err(error) => error,
    }
}

/// # Safety
/// Lend this poller's admitted state exclusively. Post once, then poll until
/// complete. Keep the queue, geometry and immutable callback tables live.
/// For data transfers, retain the admitted mapping and its descriptor, and
/// provide the aligned first PRP list page through submission. Native code
/// owns cursor access and DMA synchronization in both lock modes. Callbacks
/// must return synchronously without retaining arguments or reentering.
// SAFETY: The poller owns the request until finish releases it to the caller.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_nvme_poll(
    port: &Port,
    buffer: &Buffer,
    state: &mut State,
    start: bool,
) -> PollResult {
    let poller = Poller {
        port,
        mapping: buffer,
        depth: port.depth,
        stride: port.stride,
        id: port.id,
        sector: buffer.sector,
        limit: buffer.limit,
    };
    let outcome = if start {
        (!poller.post(state)).then_some(Outcome::NoRetry)
    } else {
        poller.check(state)
    };
    PollResult {
        outcome: outcome.unwrap_or(Outcome::Success),
        complete: outcome.is_some(),
    }
}
