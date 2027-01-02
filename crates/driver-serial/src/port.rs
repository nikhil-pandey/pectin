//! Locked PL011 operations from drivers/serial/pl011.cpp at a99b21e.
//! Each attempt ends before the IOSerialFamily callback wakes clients or waits.
#![forbid(unsafe_code)]

use crate::line::{Line, queue_flags};
use crate::pump::{self, DATA, FLAGS, INTERRUPT_MASK, RX_EMPTY, RX_STOP, Registers};
use crate::queue::{ANY_RESTART, CAPACITY, Flow, Queue, TX_STOP};
use core::mem::MaybeUninit;
use pectin_driver_serial_stream::{event, state};

const CONTROL: u32 = 0x30;
const BUSY: u32 = 8;

#[repr(C)]
pub struct Port<'a> {
    pub line: &'a mut Line,
    pub tx: &'a mut Queue,
    pub rx: &'a mut Queue,
    pub flags: &'a mut u32,
    pub flow: &'a mut Flow,
}

#[repr(u8)]
pub enum Status {
    Success,
    NotOpen,
    Unsupported,
    BadArgument,
    Busy,
    Wait,
}

#[repr(C)]
pub struct Observation {
    pub drain_ns: u64,
    pub flags: u32,
    pub status: Status,
}

#[repr(C)]
pub struct Transfer {
    pub count: u32,
    pub status: Status,
}

#[repr(C)]
pub struct Event {
    pub code: u32,
    pub value: u32,
    pub status: Status,
}

pub fn delay(event: u32, value: u32, sleep: bool) -> Option<u32> {
    (event == event::DELAY && sleep).then(|| value.div_ceil(1000))
}

/// Both stops clear ACTIVE first. The first stop can coincide with an
/// inactive IRQ, so the caller handles the flag word separately.
pub fn reset(io: &impl Registers, tx: &mut Queue, rx: &mut Queue, flow: &mut Flow) {
    io.write(INTERRUPT_MASK, 0);
    io.write(CONTROL, 0);
    io.write(0x44, 0x7ff);
    io.write(0x2c, 0);
    tx.clear();
    rx.clear();
    flow.awaiting_tx = false;
    flow.control_pending = false;
    flow.paused = false;
    flow.throttled = false;
}

impl Port<'_> {
    fn active(&self) -> bool {
        *self.flags & state::ACTIVE != 0
    }

    pub fn acquire(&mut self) {
        *self.flags = state::ACQUIRED;
        *self.line = Line {
            rate: 230400,
            bits: 16,
            parity: 1,
            stops: 2,
            send_break: false,
        };
        self.flow.flags = 0;
        self.flow.xon = 0x11;
        self.flow.xoff = 0x13;
    }

    fn control(&self, io: &impl Registers) {
        let mut control = if self.active() { 0x301 } else { 0 };
        if self.flow.wired && self.active() {
            if self.flow.flags & state::CTS != 0 {
                control |= 1 << 15;
            }
            if self.flow.flags & state::RTS != 0 {
                control |= 1 << 14;
            } else if *self.flags & state::RTS != 0 {
                control |= 1 << 11;
            }
        }
        io.write(CONTROL, control);
    }

    fn program(&self, io: &impl Registers) {
        let divisor = self.line.divisor();
        io.write(CONTROL, 0);
        io.write(0x24, divisor >> 6);
        io.write(0x28, divisor & 63);
        io.write(0x2c, self.line.format());
        self.control(io);
    }

    pub fn stop(&mut self, io: &impl Registers) {
        *self.flags &= state::ACQUIRED;
        reset(io, self.tx, self.rx, self.flow);
    }

    pub fn pump(&mut self, io: &impl Registers, tx_interrupt: bool) {
        if self.active() {
            pump::service(io, self.tx, self.rx, self.flow, *self.flags, tx_interrupt);
        }
    }

    pub fn set(&mut self, io: &impl Registers, value: u32, mask: u32) -> Status {
        if *self.flags & state::ACQUIRED == 0 {
            return Status::NotOpen;
        }
        let modem = if self.flow.wired { state::RTS } else { 0 };
        let mask = mask
            & (state::TX_EVENT | state::RX_EVENT | state::TX_ENABLE | state::RX_ENABLE | modem);
        *self.flags = (*self.flags & !mask) | (value & mask);
        if mask & state::RTS != 0 {
            self.control(io);
        }
        self.pump(io, false);
        Status::Success
    }

    pub fn observe(&self, io: &impl Registers, desired: u32, mask: u32) -> Observation {
        let mut flags = *self.flags
            | queue_flags(self.tx.cursor.count, CAPACITY)
            | (queue_flags(self.rx.cursor.count, CAPACITY) >> 7);
        if self.active() {
            let hardware = io.read(FLAGS);
            if self.flow.wired && hardware & 1 != 0 {
                flags |= state::CTS;
            }
            if self.tx.cursor.count != 0 || self.flow.control_pending || hardware & BUSY != 0 {
                flags |= state::TX_BUSY;
            }
        }
        let mut drain_ns = 0;
        let status = if !self.active() {
            Status::NotOpen
        } else if !(flags ^ desired) & mask != 0 {
            Status::Success
        } else {
            // The threshold interrupt cannot tell when the shifter becomes idle.
            if mask & flags & state::TX_BUSY != 0
                && self.tx.cursor.count == 0
                && !self.flow.control_pending
            {
                // Acquisition sets a valid rate and later line changes are validated.
                if let Some(period) = 20_000_000_000_u64.checked_div(u64::from(self.line.rate)) {
                    drain_ns = period + 100_000;
                }
            }
            Status::Wait
        };
        Observation {
            drain_ns,
            flags,
            status,
        }
    }

    pub fn execute(&mut self, io: &impl Registers, event: u32, value: u32) -> Status {
        if *self.flags & state::ACQUIRED == 0 {
            return Status::NotOpen;
        }
        // A whole Line copy in either direction reaches the freestanding
        // memcpy, which uses XNU's reserved x18. Stage each scalar and
        // commit only after the line and transmitter checks succeed.
        let mut next = Line {
            rate: self.line.rate,
            bits: self.line.bits,
            parity: self.line.parity,
            stops: self.line.stops,
            send_break: self.line.send_break,
        };
        match event {
            event::ACTIVE if value == 0 => {
                self.stop(io);
                return Status::Success;
            }
            event::ACTIVE => {
                if !self.active() {
                    *self.flags |= state::ACTIVE;
                    io.write(0x34, 0); // One-eighth FIFO thresholds.
                    self.program(io);
                }
            }
            event::TX_FLUSH => self.tx.clear(),
            event::RX_FLUSH => {
                self.rx.clear();
                for _ in 0..64 {
                    if io.read(FLAGS) & RX_EMPTY != 0 {
                        break;
                    }
                    io.read(DATA);
                }
            }
            event::DATA_RATE => next.rate = value,
            event::DATA_SIZE => next.bits = value,
            event::DATA_INTEGRITY => next.parity = value,
            event::STOP_BITS => next.stops = value,
            event::LINE_BREAK => next.send_break = value != 0,
            event::FLOW_CONTROL => {
                let hardware = if self.flow.wired {
                    state::RTS | state::CTS
                } else {
                    0
                };
                if value & !(TX_STOP | RX_STOP | ANY_RESTART | hardware) != 0 {
                    return Status::Unsupported;
                }
                self.flow.flags = value;
                if value & TX_STOP == 0 {
                    self.flow.paused = false;
                }
                self.control(io);
            }
            event::XON => self.flow.xon = value as u8,
            event::XOFF => self.flow.xoff = value as u8,
            _ => return Status::Unsupported,
        }
        if !next.valid() {
            return Status::BadArgument;
        }
        if next.rate != self.line.rate || next.format() != self.line.format() {
            if io.read(FLAGS) & BUSY != 0 && !self.line.send_break {
                return Status::Busy;
            }
            self.line.rate = next.rate;
            self.line.bits = next.bits;
            self.line.parity = next.parity;
            self.line.stops = next.stops;
            self.line.send_break = next.send_break;
            self.program(io);
        }
        self.pump(io, false);
        Status::Success
    }

    pub fn request(&self, event: u32) -> Option<u32> {
        Some(match event {
            event::ACTIVE => u32::from(self.active()),
            event::TX_SIZE | event::RX_SIZE => CAPACITY,
            event::TX_AVAILABLE => CAPACITY.wrapping_sub(self.tx.cursor.count),
            event::RX_AVAILABLE => self.rx.cursor.count,
            event::DATA_RATE | event::RX_DATA_RATE => self.line.rate,
            event::DATA_SIZE | event::RX_DATA_SIZE => self.line.bits,
            event::DATA_INTEGRITY | event::RX_DATA_INTEGRITY => self.line.parity,
            event::STOP_BITS | event::RX_STOP_BITS => self.line.stops,
            event::FLOW_CONTROL => self.flow.flags,
            event::XON => u32::from(self.flow.xon),
            event::XOFF => u32::from(self.flow.xoff),
            _ => return None,
        })
    }

    pub fn send(&mut self, io: &impl Registers, bytes: &[u8]) -> Transfer {
        let mut count = 0;
        let status = if !self.active() {
            Status::NotOpen
        } else if self.tx.cursor.count == CAPACITY {
            Status::Wait
        } else {
            for &byte in bytes {
                if self.tx.cursor.count >= CAPACITY {
                    break;
                }
                self.tx.push(u16::from(byte));
                count += 1;
            }
            self.pump(io, false);
            Status::Success
        };
        Transfer { count, status }
    }

    pub fn read(
        &mut self,
        io: &impl Registers,
        output: &mut [MaybeUninit<u8>],
        minimum: u32,
    ) -> Transfer {
        if !self.active() {
            return Transfer {
                count: 0,
                status: Status::NotOpen,
            };
        }
        let mut count = 0;
        let mut slots = output.iter_mut();
        loop {
            while self.rx.event() == event::VALID_DATA_BYTE {
                let Some(slot) = slots.next() else { break };
                slot.write(self.rx.pop());
                count += 1;
            }
            self.pump(io, false);
            if count >= minimum
                || (self.rx.cursor.count != 0 && self.rx.event() != event::VALID_DATA_BYTE)
            {
                return Transfer {
                    count,
                    status: Status::Success,
                };
            }
            if self.rx.cursor.count == 0 {
                return Transfer {
                    count,
                    status: Status::Wait,
                };
            }
        }
    }

    pub fn dequeue(&mut self, io: &impl Registers, sleep: bool) -> Event {
        let mut result = Event {
            code: self.rx.event(),
            value: 0,
            status: Status::Success,
        };
        if self.rx.cursor.count != 0 {
            result.value = self.rx.dequeue();
            self.pump(io, false);
        } else if sleep {
            result.status = if self.active() {
                Status::Wait
            } else {
                Status::NotOpen
            };
        }
        result
    }
}
