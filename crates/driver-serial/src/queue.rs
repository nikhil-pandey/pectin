//! Queue cursors and software flow control from drivers/serial/{queue.hpp,pl011.cpp}.
//! The caller checks available space or data before each operation.
#![forbid(unsafe_code)]

use pectin_driver_serial_stream::state::TX_ENABLE;

pub const CAPACITY: u32 = 4096;
const TX_STOP: u32 = 8;
const ANY_RESTART: u32 = 0x400;

#[repr(C)]
pub struct Cursor {
    pub first: u32,
    pub count: u32,
}

impl Cursor {
    pub fn push(&mut self) -> u32 {
        let slot = self.first.wrapping_add(self.count) % CAPACITY;
        self.count = self.count.wrapping_add(1);
        slot
    }

    pub fn pop(&mut self, sample: u16) -> u8 {
        self.first = self.first.wrapping_add(1) % CAPACITY;
        self.count = self.count.wrapping_sub(1);
        sample as u8
    }
}

#[repr(C)]
pub struct Queue {
    pub cursor: Cursor,
    pub bytes: [u16; CAPACITY as usize],
}

impl Queue {
    pub fn push(&mut self, sample: u16) {
        self.bytes[self.cursor.push() as usize] = sample;
    }

    pub fn pop(&mut self) -> u8 {
        let slot = self.cursor.first % CAPACITY;
        self.cursor.pop(self.bytes[slot as usize])
    }
}

#[repr(C)]
pub struct Flow {
    pub flags: u32,
    pub xon: u8,
    pub xoff: u8,
    pub paused: bool,
    pub throttled: bool,
    pub urgent: u8,
    pub control_pending: bool,
    pub awaiting_tx: bool,
}

impl Flow {
    /// Only clean RX bytes participate in software flow control. XOFF
    /// takes precedence when the configured control characters coincide.
    pub fn receive(&mut self, queue: &mut Queue, byte: u8) {
        if self.flags & TX_STOP != 0 {
            if byte == self.xoff {
                self.paused = true;
                return;
            }
            if byte == self.xon {
                self.paused = false;
                return;
            }
            if self.flags & ANY_RESTART != 0 {
                self.paused = false;
            }
        }
        queue.push(u16::from(byte));
    }
}

pub fn transmitting(flags: u32, paused: bool, count: u32) -> bool {
    flags & TX_ENABLE != 0 && !paused && count != 0
}

#[cfg(test)]
mod tests;
