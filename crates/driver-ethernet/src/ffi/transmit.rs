//! Synchronous transmit ring operations under the native driver's TX lock.

use super::descriptor::{DmaRing, TxMeta};
use crate::ring::{self, Fragment, Position, Queued, Submission, Transmit};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::num::NonZeroU32;
use core::ptr::NonNull;

type Context = *mut c_void;
type Packet = NonNull<c_void>;

#[repr(C)]
struct Control {
    context: Context,
    read: unsafe extern "C" fn(Context, u32) -> u32,
    write: unsafe extern "C" fn(Context, u32, u32),
}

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
    ring: DmaRing,
    stall: unsafe extern "C" fn(Context),
    commit: unsafe extern "C" fn(Context, u32, bool, u32),
    mark_pending: unsafe extern "C" fn(Context),
    sent: unsafe extern "C" fn(Context),
    regs: Control,
}

#[repr(C)]
struct Consumer<'a> {
    ring: DmaRing,
    records: *mut TxMeta,
    release: unsafe extern "C" fn(Packet),
    ack: Option<&'a Control>,
    acquire: unsafe extern "C" fn(),
}

#[repr(C)]
struct Recovery {
    context: Context,
    wake: unsafe extern "C" fn(Context),
    pending: unsafe extern "C" fn(Context) -> bool,
    clear_pending: unsafe extern "C" fn(Context) -> Position,
    regs: Control,
}

const _: () = {
    assert!(size_of::<Control>() == 24 && align_of::<Control>() == 8);
    assert!(offset_of!(Control, context) == 0 && offset_of!(Control, read) == 8);
    assert!(offset_of!(Control, write) == 16);
    assert!(size_of::<Fragment>() == 16 && align_of::<Fragment>() == 8);
    assert!(offset_of!(Fragment, address) == 0 && offset_of!(Fragment, bytes) == 8);
    assert!(size_of::<Mapping>() == 32 && align_of::<Mapping>() == 8);
    assert!(offset_of!(Mapping, context) == 0 && offset_of!(Mapping, next) == 8);
    assert!(offset_of!(Mapping, length) == 16 && offset_of!(Mapping, address) == 24);
    assert!(size_of::<Producer>() == 112 && align_of::<Producer>() == 8);
    assert!(offset_of!(Producer, mapping) == 0 && offset_of!(Producer, copy) == 32);
    assert!(offset_of!(Producer, ring) == 40 && offset_of!(Producer, stall) == 56);
    assert!(offset_of!(Producer, commit) == 64 && offset_of!(Producer, mark_pending) == 72);
    assert!(offset_of!(Producer, sent) == 80 && offset_of!(Producer, regs) == 88);
    assert!(size_of::<Queued>() == 1 && Queued::Sent as u8 == 0);
    assert!(Queued::Full as u8 == 1 && Queued::Dropped as u8 == 2);
    assert!(size_of::<Submission>() == 12 && align_of::<Submission>() == 4);
    assert!(offset_of!(Submission, next) == 0 && offset_of!(Submission, count) == 4);
    assert!(offset_of!(Submission, linear) == 8 && offset_of!(Submission, result) == 9);
    assert!(size_of::<Consumer>() == 48 && align_of::<Consumer>() == 8);
    assert!(offset_of!(Consumer, ring) == 0 && offset_of!(Consumer, records) == 16);
    assert!(offset_of!(Consumer, release) == 24 && offset_of!(Consumer, ack) == 32);
    assert!(offset_of!(Consumer, acquire) == 40);
    assert!(size_of::<Position>() == 16 && align_of::<Position>() == 4);
    assert!(offset_of!(Position, head) == 0 && offset_of!(Position, tail) == 4);
    assert!(offset_of!(Position, mask) == 8 && offset_of!(Position, base) == 12);
    assert!(size_of::<Recovery>() == 56 && align_of::<Recovery>() == 8);
    assert!(offset_of!(Recovery, context) == 0 && offset_of!(Recovery, wake) == 8);
    assert!(offset_of!(Recovery, pending) == 16 && offset_of!(Recovery, clear_pending) == 24);
    assert!(offset_of!(Recovery, regs) == 32);
};

impl ring::Control for Control {
    fn read(&self, offset: u32) -> u32 {
        // SAFETY: The native window covers GEM status, control and TX base.
        unsafe { (self.read)(self.context, offset) }
    }

    fn write(&self, offset: u32, value: u32) {
        // SAFETY: GEM control and status stay mapped under the TX lock.
        unsafe { (self.write)(self.context, offset, value) }
    }
}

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

impl ring::Producer for Producer {
    fn stall(&self) {
        // SAFETY: The caller holds the lock protecting the stall flag.
        unsafe { (self.stall)(self.mapping.context) }
    }

    fn commit(&self, count: u32, linear: bool, next: u32) {
        // SAFETY: The caller retained the packet and the reserved slots.
        // Native code fences before publishing the record and new head.
        unsafe { (self.commit)(self.mapping.context, count, linear, next) }
    }

    fn mark_pending(&self) {
        // SAFETY: The same TX lock protects the pending kick flag.
        unsafe { (self.mark_pending)(self.mapping.context) }
    }

    fn sent(&self) {
        // SAFETY: Native accounting runs once with the driver still live.
        unsafe { (self.sent)(self.mapping.context) }
    }
}

/// # Safety
/// Hold the transmit lock with an optional live packet, stationary mapping and
/// exclusive fragment scratch array of capacity entries, with capacity > 0.
/// All callbacks run synchronously without accessing that array. The driver
/// supplies valid cursors for its power-of-two ring and holds the copy
/// buffer when free. Keep the mapped, initialized and 16-byte aligned TX
/// descriptors live. The store barrier precedes the head status write.
/// Fence again in commit before publishing the packet record and head.
// SAFETY: The native queue lends one mapping and one packet at a time.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ethernet_submit(
    port: &Producer,
    packet: Option<Packet>,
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
    let frame = submit(
        &port.mapping,
        packet,
        parts,
        Queue {
            head,
            tail,
            mask,
            busy,
        },
        |packet| {
            // SAFETY: Admission reserved the idle shared buffer and one slot.
            // The caller checked the packet length before taking the lock.
            let address = unsafe { (port.copy)(port.mapping.context, packet, length) };
            Fragment {
                address,
                bytes: length,
            }
        },
        |words, first| {
            // SAFETY: Admission reserved the masked slots under the TX lock.
            let entry = unsafe { port.ring.slot(words.slot) };
            entry.transmit(words, first, || (port.ring.store)());
        },
    );
    ring::finish(port, &port.regs, frame)
}

pub(super) struct Queue {
    pub head: u32,
    pub tail: u32,
    pub mask: u32,
    pub busy: bool,
}

// Share the exact mapping, initialized prefix and publication path with the
// descriptor fixture. The fragments remain borrowed until the last write.
pub(super) fn submit<M: ring::Mapping>(
    mapping: &M,
    packet: Option<M::Part>,
    parts: &mut [MaybeUninit<Fragment>],
    queue: Queue,
    copy: impl FnOnce(M::Part) -> Fragment,
    write: impl FnMut(Transmit, bool),
) -> Submission {
    let Queue {
        head,
        tail,
        mask,
        busy,
    } = queue;
    let available = ring::available(head, tail, mask);
    let frame = ring::gather(mapping, packet, parts, available, busy);
    if !frame.ready {
        return frame.submission(head);
    }
    if let (true, Some(packet)) = (frame.linear, packet) {
        parts[0].write(copy(packet));
    }
    // SAFETY: A ready gather required a packet and wrote each fragment, or
    // the copy above supplied its single replacement. No callback borrows
    // this scratch storage. All addresses stay live through reclamation.
    let mapped =
        unsafe { core::slice::from_raw_parts(parts.as_ptr().cast(), frame.count as usize) };
    frame.submission(ring::publish(mapped, head, mask, write))
}

impl ring::Reclaimer for Consumer<'_> {
    type Packet = Packet;

    fn acquire(&self) {
        // SAFETY: The native barrier applies to the live DMA ring.
        unsafe { (self.acquire)() }
    }

    fn status(&self, slot: u32) -> u32 {
        // SAFETY: The locked tail is in the live, initialized TX ring.
        unsafe { self.ring.slot(slot) }.status()
    }

    fn take(&self, slot: u32) -> (Option<Packet>, u32, bool) {
        // SAFETY: The locked, returned head has a matching initialized
        // software record. GEM and the callbacks never access that record.
        let entry = unsafe { &mut *self.records.add(slot as usize) };
        entry.detach()
    }

    fn reset(&self, slot: u32, status: u32) {
        // SAFETY: The slot belongs to the completed packet being retired.
        unsafe { self.ring.slot(slot) }.reset(status);
    }

    fn release(&self, packet: Packet) {
        // SAFETY: A detached non-null packet is released once after reset.
        unsafe { (self.release)(packet) }
    }

    fn publish(&self) {
        (self.ring.store)();
    }
}

/// # Safety
/// Under the transmit lock, lend the exclusive tail and linear-buffer flag.
/// Lend a mapped, initialized, 16-byte aligned power-of-two ring and an
/// exclusive, disjoint array of initialized TxMeta records of the same
/// length. Supply load and store barriers for the shared DMA page.
/// Head and tail are valid cursors. Each queued head owns a disjoint packet
/// chain ending by head. Native operations cannot reenter or access the two
/// borrowed fields. The controller supplies only the volatile status word.
/// Submission also lends a mapped GEM for the initial acknowledgement.
// SAFETY: The adapter retains the ring, records and release operation until return.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ethernet_reclaim(
    consumer: &Consumer<'_>,
    tail: &mut u32,
    head: u32,
    mask: u32,
    busy: &mut bool,
) -> u32 {
    if let Some(regs) = consumer.ack {
        ring::acknowledge(regs);
    }
    ring::reclaim(consumer, tail, head, mask, busy)
}

impl ring::Recovery for Recovery {
    fn wake(&self) {
        // SAFETY: Native code verifies attachment before restarting ifnet.
        unsafe { (self.wake)(self.context) }
    }

    fn pending(&self) -> bool {
        // SAFETY: The transmit lock protects the pending kick flag.
        unsafe { (self.pending)(self.context) }
    }

    fn clear_pending(&self) -> Position {
        // SAFETY: Reclaim has returned the tail and the caller still owns
        // the locked software queue. Only a copy of its cursors is returned.
        unsafe { (self.clear_pending)(self.context) }
    }
}

/// # Safety
/// Hold the TX lock and keep the interface, ring and MMIO window live.
/// Reclamation must have ended and completed stores must be visible before
/// the interface can be restarted.
// SAFETY: This phase borrows no driver fields across the wake callback.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ethernet_recover(port: &Recovery, completed: u32, stalled: bool) {
    ring::recover(port, &port.regs, completed, stalled);
}
