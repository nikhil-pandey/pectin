//! RP1 PL011 FIFO service from drivers/serial/pl011.cpp at 4f4f306.
//! The active port and both queues stay locked throughout the call.
#![forbid(unsafe_code)]

use pectin_driver_serial_stream::state::RX_ENABLE;

use crate::queue::{CAPACITY, Flow, Queue, transmitting};

pub const DATA: u32 = 0;
const CLEAR_ERRORS: u32 = 4;
pub const FLAGS: u32 = 0x18;
pub const INTERRUPT_MASK: u32 = 0x38;
pub const RX_EMPTY: u32 = 16;
const TX_FULL: u32 = 32;
pub const RX_STOP: u32 = 16;

pub trait Registers {
    fn read(&self, offset: u32) -> u32;
    fn write(&self, offset: u32, value: u32);
}

impl Flow {
    fn throttle(&mut self, count: u32) {
        let enabled = self.flags & RX_STOP != 0;
        let stop = enabled && count >= CAPACITY * 3 / 4;
        let resume = !enabled || count <= CAPACITY / 4;
        if (!self.throttled && stop) || (self.throttled && resume) {
            self.throttled = !self.throttled;
            self.urgent = if self.throttled { self.xoff } else { self.xon };
            self.control_pending = true;
        }
    }
}

pub fn service(
    io: &impl Registers,
    tx: &mut Queue,
    rx: &mut Queue,
    flow: &mut Flow,
    flags: u32,
    tx_interrupt: bool,
) {
    let receive = flags & RX_ENABLE != 0;
    if receive {
        // Bound a hard interrupt even when the peer sends continuously.
        for _ in 0..64 {
            if rx.cursor.count >= CAPACITY || io.read(FLAGS) & RX_EMPTY != 0 {
                break;
            }
            let sample = io.read(DATA) as u16;
            if sample & 0xf00 != 0 {
                io.write(CLEAR_ERRORS, 0);
                rx.push(sample);
            } else {
                flow.receive(rx, sample as u8);
            }
        }
    }
    flow.throttle(rx.cursor.count);

    // Prime an idle transmitter or service its threshold interrupt. Refilling
    // the 32-entry FIFO on every RX interrupt can starve the receiver.
    if tx_interrupt || !flow.awaiting_tx {
        for _ in 0..16 {
            if !flow.control_pending && !transmitting(flags, flow.paused, tx.cursor.count) {
                break;
            }
            if io.read(FLAGS) & TX_FULL != 0 {
                break;
            }
            let byte = if flow.control_pending {
                flow.urgent
            } else {
                tx.pop()
            };
            io.write(DATA, u32::from(byte));
            flow.control_pending = false;
        }
    }

    let mut mask = if flow.wired { 2 } else { 0 };
    if receive && rx.cursor.count < CAPACITY {
        mask |= 0x7d0; // RX data, timeout and errors
    }
    flow.awaiting_tx = transmitting(flags, flow.paused, tx.cursor.count) || flow.control_pending;
    if flow.awaiting_tx {
        mask |= 32;
    }
    io.write(INTERRUPT_MASK, mask);
}
