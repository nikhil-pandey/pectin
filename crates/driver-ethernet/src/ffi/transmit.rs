//! Synchronous transmit ring operations under the native driver's TX lock.

use crate::ring::{self, Fragment, Transmit};
use core::ffi::c_void;
use core::mem::offset_of;
use core::ptr::NonNull;

type Context = *mut c_void;
type Packet = NonNull<c_void>;
type Write = unsafe extern "C" fn(Context, Transmit, bool);

#[repr(C)]
struct Completed {
    packet: Option<Packet>,
    descriptors: u32,
    linear: bool,
}

#[repr(C)]
struct Consumer {
    context: Context,
    status: unsafe extern "C" fn(Context, u32) -> u32,
    take: unsafe extern "C" fn(Context, u32) -> Completed,
    reset: unsafe extern "C" fn(Context, u32, u32),
    release: unsafe extern "C" fn(Context, Packet),
}

const _: () = {
    assert!(size_of::<Fragment>() == 16 && align_of::<Fragment>() == 8);
    assert!(offset_of!(Fragment, address) == 0 && offset_of!(Fragment, bytes) == 8);
    assert!(size_of::<Completed>() == 16 && align_of::<Completed>() == 8);
    assert!(offset_of!(Completed, packet) == 0 && offset_of!(Completed, descriptors) == 8);
    assert!(offset_of!(Completed, linear) == 12);
    assert!(size_of::<Consumer>() == 40 && align_of::<Consumer>() == 8);
    assert!(offset_of!(Consumer, context) == 0 && offset_of!(Consumer, status) == 8);
    assert!(offset_of!(Consumer, take) == 16 && offset_of!(Consumer, reset) == 24);
    assert!(offset_of!(Consumer, release) == 32);
};

/// # Safety
/// Lend count initialized fragments in one immutable allocation, disjoint
/// from the live ring. Supply its power-of-two size minus one and reserve
/// the indicated slots. The synchronous writer stores the words in order
/// and fences before writing the head status. Fence again before use.
// SAFETY: The template in ethernet_policy.hpp keeps the writer and array live.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ethernet_publish(
    parts: *const Fragment,
    count: u32,
    head: u32,
    mask: u32,
    context: Context,
    write: Write,
) -> u32 {
    let parts = if count == 0 {
        &[]
    } else {
        // SAFETY: The caller lends precisely this prefix. Even the largest
        // u32 count of 16-byte entries fits in isize on both targets.
        unsafe { core::slice::from_raw_parts(parts, count as usize) }
    };
    ring::publish(parts, head, mask, |entry, first| {
        // SAFETY: Each slot is masked and the native owner holds the lock.
        unsafe { write(context, entry, first) }
    })
}

impl ring::Reclaimer for Consumer {
    type Packet = Packet;

    fn status(&self, slot: u32) -> u32 {
        // SAFETY: The native descriptor stays mapped for this volatile read.
        unsafe { (self.status)(self.context, slot) }
    }

    fn take(&self, slot: u32) -> (Option<Packet>, u32, bool) {
        // SAFETY: Only a returned head slot can surrender its packet. The
        // native owner clears its private metadata before returning a copy.
        let entry = unsafe { (self.take)(self.context, slot) };
        (entry.packet, entry.descriptors, entry.linear)
    }

    fn reset(&self, slot: u32, status: u32) {
        // SAFETY: The slot belongs to the completed packet being retired.
        unsafe { (self.reset)(self.context, slot, status) }
    }

    fn release(&self, packet: Packet) {
        // SAFETY: A detached non-null packet is released once after reset.
        unsafe { (self.release)(self.context, packet) }
    }
}

/// # Safety
/// Under the transmit lock, lend the exclusive tail and linear-buffer flag.
/// Keep the power-of-two ring and software metadata live through all calls.
/// Head and tail are valid cursors. Each queued head owns a disjoint packet
/// chain ending by head. Native operations cannot reenter or access the two
/// borrowed fields. The controller supplies only the volatile status word.
// SAFETY: The adapter retains the ring, records and release operation until return.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ethernet_reclaim(
    consumer: &Consumer,
    tail: &mut u32,
    head: u32,
    mask: u32,
    busy: &mut bool,
) -> u32 {
    ring::reclaim(consumer, tail, head, mask, busy)
}
