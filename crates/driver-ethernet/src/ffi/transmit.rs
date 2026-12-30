//! Synchronous transmit ring operations under the native driver's TX lock.

use crate::ring::{self, Fragment, Queued, Submission, Transmit};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::num::NonZeroU32;
use core::ptr::NonNull;

type Context = *mut c_void;
type Packet = NonNull<c_void>;
type Write = unsafe extern "C" fn(Context, Transmit, bool);

#[repr(C)]
struct Mapping {
    context: Context,
    next: unsafe extern "C" fn(Context, Packet) -> Option<Packet>,
    length: unsafe extern "C" fn(Context, Packet) -> usize,
    address: unsafe extern "C" fn(Context, Packet, usize) -> u64,
}

#[repr(C)]
struct Producer {
    mapping: Mapping,
    copy: unsafe extern "C" fn(Context, Packet, u32) -> u64,
    write: Write,
}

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
    assert!(size_of::<Mapping>() == 32 && align_of::<Mapping>() == 8);
    assert!(offset_of!(Mapping, context) == 0 && offset_of!(Mapping, next) == 8);
    assert!(offset_of!(Mapping, length) == 16 && offset_of!(Mapping, address) == 24);
    assert!(size_of::<Producer>() == 48 && align_of::<Producer>() == 8);
    assert!(offset_of!(Producer, mapping) == 0 && offset_of!(Producer, copy) == 32);
    assert!(offset_of!(Producer, write) == 40);
    assert!(size_of::<Queued>() == 1 && Queued::Sent as u8 == 0);
    assert!(Queued::Full as u8 == 1 && Queued::Dropped as u8 == 2);
    assert!(size_of::<Submission>() == 12 && align_of::<Submission>() == 4);
    assert!(offset_of!(Submission, next) == 0 && offset_of!(Submission, count) == 4);
    assert!(offset_of!(Submission, linear) == 8 && offset_of!(Submission, result) == 9);
    assert!(size_of::<Completed>() == 16 && align_of::<Completed>() == 8);
    assert!(offset_of!(Completed, packet) == 0 && offset_of!(Completed, descriptors) == 8);
    assert!(offset_of!(Completed, linear) == 12);
    assert!(size_of::<Consumer>() == 40 && align_of::<Consumer>() == 8);
    assert!(offset_of!(Consumer, context) == 0 && offset_of!(Consumer, status) == 8);
    assert!(offset_of!(Consumer, take) == 16 && offset_of!(Consumer, reset) == 24);
    assert!(offset_of!(Consumer, release) == 32);
};

impl ring::Mapping for Mapping {
    type Part = Packet;

    fn next(&self, part: Packet) -> Option<Packet> {
        // SAFETY: The caller retains the complete chain until return.
        unsafe { (self.next)(self.context, part) }
    }

    fn length(&self, part: Packet) -> usize {
        // SAFETY: This packet component came from the matching native chain.
        unsafe { (self.length)(self.context, part) }
    }

    fn address(&self, part: Packet, bytes: usize) -> u64 {
        // SAFETY: The live component reported this nonzero length. Native
        // code alone owns the data pointer, cache operation and DMA address.
        unsafe { (self.address)(self.context, part, bytes) }
    }
}

/// # Safety
/// Hold the transmit lock with a live packet, stationary mapping and
/// exclusive fragment scratch array of capacity entries, with capacity > 0.
/// All callbacks run synchronously without accessing that array. The driver
/// supplies valid cursors for its power-of-two ring and holds the copy
/// buffer when free. Fence after a successful return before publishing
/// the software head or starting the transmitter.
// SAFETY: The native queue lends one mapping and one packet at a time.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ethernet_submit(
    port: &Producer,
    packet: Packet,
    length: u32,
    parts: *mut MaybeUninit<Fragment>,
    capacity: NonZeroU32,
    head: u32,
    tail: u32,
    mask: u32,
    busy: bool,
) -> Submission {
    // SAFETY: The caller lends the full array. A u32 count of 16-byte
    // fragments fits in isize on both targets. Only the prefix is written.
    let parts = unsafe { core::slice::from_raw_parts_mut(parts, capacity.get() as usize) };
    let available = ring::available(head, tail, mask);
    let frame = ring::gather(&port.mapping, Some(packet), parts, 0, available, busy);
    if !frame.ready {
        return frame.submission(head);
    }
    let context = port.mapping.context;
    if frame.linear {
        // SAFETY: Admission reserved the idle shared buffer and one slot.
        // The caller checked the packet length before taking the lock.
        let address = unsafe { (port.copy)(context, packet, length) };
        parts[0].write(Fragment {
            address,
            bytes: length,
        });
    }
    // SAFETY: A ready gather starting at zero wrote each fragment, or
    // the copy above supplied its single replacement. No callback borrows
    // this scratch storage. All addresses stay live through reclamation.
    let mapped =
        unsafe { core::slice::from_raw_parts(parts.as_ptr().cast(), frame.count as usize) };
    let next = ring::publish(mapped, head, mask, |entry, first| {
        // SAFETY: Admission reserved these slots under the transmit lock.
        unsafe { (port.write)(context, entry, first) }
    });
    frame.submission(next)
}

#[cfg(not(target_os = "none"))]
/// # Safety
/// Lend an optional live chain and the host fixture's exclusive array of
/// capacity slots. Native calls may not inspect the borrowed scratch area.
// SAFETY: The host fixture checks the production gather independently.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ethernet_gather(
    mapping: &Mapping,
    packet: Option<Packet>,
    parts: *mut MaybeUninit<Fragment>,
    capacity: u32,
    count: u32,
    available: u32,
    busy: bool,
) -> ring::Gather {
    // SAFETY: The checked native template supplies exactly capacity slots.
    let output = unsafe { core::slice::from_raw_parts_mut(parts, capacity as usize) };
    ring::gather(mapping, packet, output, count, available, busy)
}

#[cfg(not(target_os = "none"))]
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
