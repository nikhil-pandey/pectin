//! GEM descriptor and packet policy from drivers/ethernet at fa7c578.
//! Native code owns the DMA rings, mbufs, register writes and fences.
#![forbid(unsafe_code)]

const DESCRIPTOR_BYTES: u32 = 16;
const RX_WRAP: u32 = 2;
const TX_OWNED: u32 = 1 << 31;
const TX_WRAP: u32 = 1 << 30;
const FINAL_FRAGMENT: u32 = 1 << 15;
const HEADER_BYTES: u32 = 14;
const MAX_FRAME: u32 = 1522;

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

#[repr(C)]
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

#[repr(C)]
pub struct Transmit {
    pub slot: u32,
    pub low: u32,
    pub high: u32,
    pub status: u32,
}

// Native code publishes fragments in reverse. The last fragment in the
// packet is the first one prepared, and only the head transfers ownership.
pub fn transmit(
    address: u64,
    bytes: u32,
    head: u32,
    remaining: u32,
    count: u32,
    mask: u32,
) -> Transmit {
    let slot = advance(head, remaining.wrapping_sub(1), mask);
    let mut status = bytes & 0x3fff;
    if remaining == count {
        status |= FINAL_FRAGMENT;
    }
    if slot == mask {
        status |= TX_WRAP;
    }
    Transmit {
        slot,
        low: address as u32,
        high: (address >> 32) as u32,
        status,
    }
}

#[repr(C)]
pub struct Frame {
    pub bytes: u32,
    pub complete: bool,
    pub deliver: bool,
}

pub fn received(status: u32, capacity: u32) -> Frame {
    let bytes = status & 0x1fff;
    let complete = status & 0xc000 == 0xc000;
    Frame {
        bytes,
        complete,
        deliver: complete && (HEADER_BYTES..=capacity).contains(&bytes),
    }
}

pub fn valid_length(bytes: u64) -> bool {
    (u64::from(HEADER_BYTES)..=u64::from(MAX_FRAME)).contains(&bytes)
}

#[repr(C)]
pub struct Gather {
    pub count: u32,
    pub linear: bool,
    pub ready: bool,
}

// The first unmappable fragment makes the entire packet use the single
// shared copy buffer. Its descriptor remains required even if the ring is full.
pub fn gather(count: u32, unmappable: bool, available: u32, busy: bool) -> Gather {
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

#[repr(C)]
pub struct Retirement {
    pub descriptors: u32,
    pub busy: bool,
}

pub fn retire(count: u32, linear: bool, busy: bool) -> Retirement {
    Retirement {
        descriptors: count.max(1),
        busy: busy && !linear,
    }
}

// Once the transmitter has stopped, TBQP points to the next descriptor.
// The register and ring base are both low halves of DMA addresses.
pub fn restart(pointer: u32, base: u32, head: u32, mask: u32) -> bool {
    let next = pointer.wrapping_sub(base) / DESCRIPTOR_BYTES;
    next & mask != head
}

#[repr(C)]
pub struct Secondary {
    pub offset: u32,
    pub rx: u32,
    pub tx: u32,
    pub enabled: bool,
}

// DCFG6 bits 1..7 enumerate unused priority queues. Each enabled queue
// points at the same pair of parked descriptors.
pub fn secondary(index: u32, enabled: u32, parked: u64) -> Secondary {
    Secondary {
        offset: index.wrapping_mul(4),
        rx: parked as u32,
        tx: (parked as u32).wrapping_add(DESCRIPTOR_BYTES),
        enabled: index < 7 && enabled & (2 << index) != 0,
    }
}
