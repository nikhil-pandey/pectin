//! Queue cursors and software flow control from drivers/serial/{queue.hpp,pl011.cpp}.
//! The caller checks available space or data before each operation.
#![forbid(unsafe_code)]

pub const CAPACITY: u32 = 4096;
const TX_STOP: u32 = 8;
const ANY_RESTART: u32 = 0x400;
const TX_ENABLE: u32 = 0x2000_0000;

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
pub struct Flow {
    pub flags: u32,
    pub xon: u8,
    pub xoff: u8,
    pub paused: bool,
}

impl Flow {
    /// Only clean RX bytes participate in software flow control. XOFF
    /// takes precedence when the configured control characters coincide.
    pub fn receive(&mut self, queue: &mut Cursor, byte: u8) -> Option<u32> {
        if self.flags & TX_STOP != 0 {
            if byte == self.xoff {
                self.paused = true;
                return None;
            }
            if byte == self.xon {
                self.paused = false;
                return None;
            }
            if self.flags & ANY_RESTART != 0 {
                self.paused = false;
            }
        }
        Some(queue.push())
    }
}

pub fn transmitting(flags: u32, paused: bool, count: u32) -> bool {
    flags & TX_ENABLE != 0 && !paused && count != 0
}

#[cfg(test)]
mod tests;
