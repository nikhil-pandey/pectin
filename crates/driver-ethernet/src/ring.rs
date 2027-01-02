//! GEM descriptor and packet policy from drivers/ethernet at fa7c578.
//! Native code owns the DMA rings, mbufs, register writes and fences.
#![forbid(unsafe_code)]

pub mod queues;

use core::mem::MaybeUninit;

use crate::interface::{Checksum, checksum};

const DESCRIPTOR_BYTES: u32 = 16;
const RX_OWNED: u32 = 1;
const RX_WRAP: u32 = 2;
const TX_OWNED: u32 = 1 << 31;
const TX_WRAP: u32 = 1 << 30;
const FINAL_FRAGMENT: u32 = 1 << 15;
const HEADER_BYTES: u32 = 14;
const MAX_FRAME: u32 = 1522;
const NCR: u32 = 0;
const TSTART: u32 = 1 << 9;
const TSR: u32 = 0x14;
const TGO: u32 = 1 << 3;
const TBQP: u32 = 0x1c;

// Ring<Size> checks that Size is a power of two and supplies Size - 1.
pub fn available(head: u32, tail: u32, mask: u32) -> u32 {
    // Leave one slot between the producer and the consumer.
    tail.wrapping_sub(head).wrapping_sub(1) & mask
}

pub fn advance(head: u32, count: u32, mask: u32) -> u32 {
    head.wrapping_add(count) & mask
}

pub fn idle(slot: u32, mask: u32) -> u32 {
    TX_OWNED | if slot == mask { TX_WRAP } else { 0 }
}

#[cfg_attr(test, derive(Clone, Copy, Default))]
pub struct Receive {
    pub low: u32,
    pub high: u32,
}

pub fn receive(address: u64, slot: u32, mask: u32) -> Receive {
    // The low word clears RX_USED and must be written after the store fence.
    Receive {
        low: (address as u32 & !3) | if slot == mask { RX_WRAP } else { 0 },
        high: (address >> 32) as u32,
    }
}

pub struct Transmit {
    pub slot: u32,
    pub low: u32,
    pub high: u32,
    pub status: u32,
}

#[repr(C)]
pub struct Fragment {
    pub address: u64,
    pub bytes: u32,
}

// Prepare the last fragment first. Publishing the head hands the entire
// packet to GEM, so its status write needs a fence after all addresses.
pub fn publish(
    parts: &[Fragment],
    head: u32,
    mask: u32,
    mut write: impl FnMut(Transmit, bool),
) -> u32 {
    let count = parts.len() as u32;
    for (index, part) in parts.iter().enumerate().rev() {
        let offset = index as u32;
        let slot = advance(head, offset, mask);
        let mut status = part.bytes & 0x3fff;
        if offset + 1 == count {
            status |= FINAL_FRAGMENT;
        }
        if slot == mask {
            status |= TX_WRAP;
        }
        write(
            Transmit {
                slot,
                low: part.address as u32,
                high: (part.address >> 32) as u32,
                status,
            },
            offset == 0,
        );
    }
    advance(head, count, mask)
}

struct Frame {
    bytes: u32,
    complete: bool,
    deliver: bool,
}

fn received(status: u32, capacity: u32) -> Frame {
    let bytes = status & 0x1fff;
    let complete = status & 0xc000 == 0xc000;
    Frame {
        bytes,
        complete,
        deliver: complete && (HEADER_BYTES..=capacity).contains(&bytes),
    }
}

#[repr(C)]
pub struct Delivery {
    pub bytes: u32,
    pub payload: u32,
    pub checked: Checksum,
}

#[repr(C)]
#[derive(Default)]
pub struct Batch {
    pub taken: u32,
    pub packets: u32,
    pub bytes: u32,
    pub errors: u32,
    pub dropped: u32,
}

pub trait Receiver {
    fn acquire(&self);
    fn low(&self, slot: u32) -> u32;
    fn status(&self, slot: u32) -> u32;
    fn replace(&self, slot: u32, delivery: Delivery) -> u64;
    fn recycle(&self, slot: u32, dropped: bool) -> u64;
    fn write(&self, slot: u32, words: Receive);
    fn append(&self);
}

// The worker's budget counts consumed slots. XNU's poll result counts
// delivered packets and their complete on-wire lengths. Every consumed
// slot gets a buffer before the old one can enter the input chain.
pub fn drain(
    ring: &impl Receiver,
    cursor: &mut u32,
    mask: u32,
    budget: u32,
    capacity: u32,
) -> Batch {
    let mut batch = Batch::default();
    ring.acquire();
    while batch.taken < budget {
        let slot = *cursor;
        if ring.low(slot) & RX_OWNED == 0 {
            break;
        }
        ring.acquire();
        let status = ring.status(slot);
        *cursor = advance(slot, 1, mask);
        batch.taken += 1;
        let frame = received(status, capacity);
        if frame.deliver {
            let address = ring.replace(
                slot,
                Delivery {
                    bytes: frame.bytes,
                    payload: frame.bytes - HEADER_BYTES,
                    checked: checksum(status),
                },
            );
            // alloc_rx_mbuf rejects a zero physical address.
            if address != 0 {
                ring.write(slot, receive(address, slot, mask));
                ring.append();
                batch.packets += 1;
                batch.bytes = batch.bytes.wrapping_add(frame.bytes);
                continue;
            }
        }
        if frame.complete {
            batch.dropped += 1;
        } else {
            batch.errors += 1;
        }
        let address = ring.recycle(slot, frame.complete);
        ring.write(slot, receive(address, slot, mask));
    }
    batch
}

pub fn valid_length(bytes: u64) -> bool {
    (u64::from(HEADER_BYTES)..=u64::from(MAX_FRAME)).contains(&bytes)
}

pub struct Gather {
    pub count: u32,
    pub linear: bool,
    pub ready: bool,
}

// The first unmappable fragment makes the entire packet use the single
// shared copy buffer. Its descriptor remains required even if the ring is full.
fn gathered(count: u32, unmappable: bool, available: u32, busy: bool) -> Gather {
    if unmappable {
        Gather {
            count: 1,
            linear: true,
            ready: !busy && available != 0,
        }
    } else {
        Gather {
            count,
            linear: false,
            ready: count != 0 && count <= available,
        }
    }
}

pub trait Mapping {
    type Part: Copy;
    fn next(&self, part: Self::Part) -> Option<Self::Part>;
    fn length(&self, part: Self::Part) -> usize;
    fn address(&self, part: Self::Part, bytes: usize) -> u64;
}

// A zero-length mbuf consumes no slot. Do not map a fragment beyond the
// packet limit or inspect the rest of a chain that already needs copying.
pub fn gather<M: Mapping>(
    mapping: &M,
    mut part: Option<M::Part>,
    parts: &mut [MaybeUninit<Fragment>],
    available: u32,
    busy: bool,
) -> Gather {
    let mut count = 0;
    while let Some(current) = part {
        let bytes = mapping.length(current);
        if bytes != 0 {
            let Some(slot) = parts.get_mut(count as usize) else {
                return gathered(count, true, available, busy);
            };
            let address = mapping.address(current, bytes);
            if address == 0 {
                return gathered(count, true, available, busy);
            }
            slot.write(Fragment {
                address,
                bytes: bytes as u32,
            });
            count += 1;
        }
        part = mapping.next(current);
    }
    gathered(count, false, available, busy)
}

#[repr(u8)]
#[derive(PartialEq, Eq)]
pub enum Queued {
    Sent,
    Full,
    Dropped,
}

#[repr(C)]
pub struct Submission {
    pub next: u32,
    pub count: u32,
    pub linear: bool,
    pub result: Queued,
}

impl Gather {
    pub fn submission(&self, next: u32) -> Submission {
        let result = if self.ready {
            Queued::Sent
        } else if self.count == 0 {
            Queued::Dropped
        } else {
            Queued::Full
        };
        Submission {
            next,
            count: self.count,
            linear: self.linear,
            result,
        }
    }
}

pub trait Control {
    fn read(&self, offset: u32) -> u32;
    fn write(&self, offset: u32, value: u32);
}

fn start(regs: &impl Control) {
    regs.write(NCR, regs.read(NCR) | TSTART);
}

pub trait Producer {
    fn stall(&self);
    fn commit(&self, count: u32, linear: bool, next: u32);
    fn mark_pending(&self);
    fn sent(&self);
}

// Commit the packet record only after all descriptors have been written.
// GEM may ignore a TSTART while transmitting. Keep any previous pending
// kick until the completion path checks where the transmitter stopped.
pub fn finish(port: &impl Producer, regs: &impl Control, frame: Submission) -> Submission {
    match frame.result {
        Queued::Full => port.stall(),
        Queued::Dropped => {}
        Queued::Sent => {
            port.commit(frame.count, frame.linear, frame.next);
            if regs.read(TSR) & TGO != 0 {
                port.mark_pending();
            }
            start(regs);
            port.sent();
        }
    }
    frame
}

pub trait Reclaimer {
    type Packet;
    fn acquire(&self);
    fn status(&self, slot: u32) -> u32;
    fn take(&self, slot: u32) -> (Option<Self::Packet>, u32, bool);
    fn reset(&self, slot: u32, status: u32);
    fn release(&self, packet: Self::Packet);
    fn publish(&self);
}

// Submission acknowledges the low status byte before inspecting the ring.
// The interrupt worker has its own ISR acknowledgement and skips this one.
pub fn acknowledge(regs: &impl Control) {
    let status = regs.read(TSR) & 0xff;
    if status != 0 {
        regs.write(TSR, status);
    }
}

// Only the head carries ownership. Retire all of its descriptors before
// releasing the packet and checking the next head, even across a wrap.
pub fn reclaim(
    ring: &impl Reclaimer,
    tail: &mut u32,
    head: u32,
    mask: u32,
    busy: &mut bool,
) -> u32 {
    ring.acquire();
    let mut done = 0;
    while *tail != head && ring.status(*tail) & TX_OWNED != 0 {
        let (packet, descriptors, linear) = ring.take(*tail);
        if linear {
            *busy = false;
        }
        for _ in 0..descriptors.max(1) {
            ring.reset(*tail, idle(*tail, mask));
            *tail = advance(*tail, 1, mask);
        }
        if let Some(packet) = packet {
            ring.release(packet);
        }
        done += 1;
    }
    if done != 0 {
        ring.publish();
    }
    done
}

#[repr(C)]
pub struct Position {
    pub head: u32,
    pub tail: u32,
    pub mask: u32,
    pub base: u32,
}

pub trait Recovery {
    fn wake(&self);
    fn pending(&self) -> bool;
    fn clear_pending(&self) -> Position;
}

// A TSTART issued while GEM is transmitting can be missed. After
// reclamation, restart a stalled interface first, then check the device.
pub fn recover(port: &impl Recovery, regs: &impl Control, completed: u32, stalled: bool) {
    if completed != 0 && stalled {
        port.wake();
    }
    if !port.pending() || regs.read(TSR) & TGO != 0 {
        return;
    }
    let ring = port.clear_pending();
    if ring.head == ring.tail {
        return;
    }
    // TBQP is the low half of the next descriptor's DMA address.
    let next = regs.read(TBQP).wrapping_sub(ring.base) / DESCRIPTOR_BYTES;
    if next & ring.mask != ring.head {
        start(regs);
    }
}

#[cfg(test)]
mod tests;
