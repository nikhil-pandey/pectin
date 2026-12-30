//! GIC-400 setup and IRQ redelivery from kernel/translation/gic.h at 15eaedfa.
//! Word indices address 32-bit registers. Only SGI redelivery uses a byte offset.
#![forbid(unsafe_code)]

use crate::irq::{ID_MASK, VIRTUAL_TIMER};

const GROUP: usize = 0x80 / 4;
pub const ENABLE: usize = 0x100 / 4;
const PENDING: usize = 0x200 / 4;
const PRIORITY: usize = 0x400 / 4;
const TARGETS: usize = 0x800 / 4;
const SEND_PENDING: usize = 0xf20;
const DEFAULT_PRIORITY: u32 = 0xa0a0_a0a0;
pub const ENABLE_GROUPS: u32 = 3;
pub const PRIORITY_MASK: usize = 1;
const BINARY_POINT: usize = 2;

pub fn shared(lines: u32, mut write: impl FnMut(usize, u32)) {
    // The first 32 lines are banked. Route each shared line to CPU 0
    // until the driver assigns its affinity.
    let lines = lines.min(ID_MASK + 1) as usize;
    for line in (32..lines).step_by(32) {
        write(GROUP + line / 32, u32::MAX);
    }
    for line in (32..lines).step_by(4) {
        write(PRIORITY + line / 4, DEFAULT_PRIORITY);
        write(TARGETS + line / 4, 0x0101_0101);
    }
    write(0, ENABLE_GROUPS);
}

pub fn local(mut write: impl FnMut(usize, u32)) {
    write(GROUP, u32::MAX);
    for index in PRIORITY..PRIORITY + 8 {
        write(index, DEFAULT_PRIORITY);
    }
    write(ENABLE, (1 << VIRTUAL_TIMER) | 0xffff);
}

pub fn interface(control: impl FnOnce() -> u32, mut write: impl FnMut(usize, u32)) {
    write(BINARY_POINT, 0);
    write(PRIORITY_MASK, 0xf0);
    write(0, (control() & 0x60) | 1);
}

pub fn redeliver(token: u32, word: impl FnOnce(usize, u32), byte: impl FnOnce(usize, u8)) {
    let id = (token & ID_MASK) as usize;
    if id < 16 {
        // An SGI pending byte selects the originating CPU from the token.
        byte(SEND_PENDING + id, 1 << ((token >> 10) & 7));
    } else {
        word(PENDING + id / 32, 1 << (id % 32));
    }
}

#[cfg(test)]
mod tests;
