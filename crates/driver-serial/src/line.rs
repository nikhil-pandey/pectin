//! RP1 PL011 and IOSerialFamily policy from drivers/serial/line.hpp.
#![forbid(unsafe_code)]

/// IOSerialFamily supplies rates and frame lengths in half units.
#[repr(C)]
pub struct Line {
    pub rate: u32,
    pub bits: u32,
    pub parity: u32,
    pub stops: u32,
    pub send_break: bool,
}

impl Line {
    /// With RP1's 50 MHz XOSC the PL011 latches this 16.6 divisor on the LCR_H write.
    pub fn divisor(&self) -> u32 {
        if self.rate == 0 || self.rate > 6_250_000 {
            return 0;
        }
        let divisor = (400_000_000 + self.rate / 2) / self.rate;
        if (64..0x40_0000).contains(&divisor) {
            divisor
        } else {
            0
        }
    }

    pub fn valid(&self) -> bool {
        self.divisor() != 0
            && (10..=16).contains(&self.bits)
            && self.bits & 1 == 0
            && matches!(self.stops, 2 | 4)
            && (1..=5).contains(&self.parity)
    }

    pub fn format(&self) -> u32 {
        let width = (self.bits / 2).wrapping_sub(5) << 5;
        width
            | 0x10 // Enable the FIFO.
            | (u32::from(self.stops == 4) << 3)
            | (u32::from(self.parity > 1) << 1)
            | (u32::from(matches!(self.parity, 3 | 5)) << 2)
            | (u32::from(self.parity >= 4) << 7)
            | u32::from(self.send_break)
    }
}

// IOSerialStreamSync event and state encodings in drivers/serial/stream.hpp.
const HARDWARE_OVERRUN: u32 = 26 << 2;
const LINE_BREAK: u32 = (62 << 2) | 1;
const INTEGRITY_ERROR: u32 = 24 << 2;
const FRAMING_ERROR: u32 = 23 << 2;
const VALID_DATA_BYTE: u32 = (21 << 2) | 1;

// PL011 DR may report an earlier overrun alongside a valid byte. Deliver
// the overflow first so the native dequeue can preserve the byte.
pub fn receive_event(sample: u32) -> u32 {
    if sample & 0x800 != 0 {
        HARDWARE_OVERRUN
    } else if sample & 0x400 != 0 {
        LINE_BREAK
    } else if sample & 0x200 != 0 {
        INTEGRITY_ERROR
    } else if sample & 0x100 != 0 {
        FRAMING_ERROR
    } else {
        VALID_DATA_BYTE
    }
}

const TXQ_EMPTY: u32 = 0x0400_0000;
const TXQ_LOW_WATER: u32 = 0x0200_0000;
const TXQ_HIGH_WATER: u32 = 0x0100_0000;
const TXQ_FULL: u32 = 0x0080_0000;

pub fn queue_flags(count: u32, capacity: u32) -> u32 {
    let mut flags = 0;
    if count == 0 {
        flags |= TXQ_EMPTY;
    }
    if count <= capacity / 4 {
        flags |= TXQ_LOW_WATER;
    }
    if count >= capacity.wrapping_mul(3) / 4 {
        flags |= TXQ_HIGH_WATER;
    }
    if count == capacity {
        flags |= TXQ_FULL;
    }
    flags
}
