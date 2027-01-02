//! IOSerialFamily callbacks in bluetooth_cyw43455.cpp at 1fdde29.
//! Each operation runs with the port locked. A wait ends the borrow, and
//! the caller retries with a fresh view after reacquiring the lock.
#![forbid(unsafe_code)]

use crate::h4;
use crate::port::{Channel, Effects, Port};
use crate::ring::{RX, TX};
use pectin_driver_serial_stream::{event, state};

const MODEM: u32 = state::DTR | state::RTS | state::CTS | state::CARRIER | state::DSR;
const IDLE: u32 = state::TX_EMPTY | state::TX_LOW | MODEM;
const WRITABLE: u32 = state::TX_ENABLE
    | state::RX_ENABLE
    | state::TX_EVENT
    | state::RX_EVENT
    | state::DTR
    | state::RTS;

#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub struct Session {
    pub baud: u32,
    pub bits: u32,
    pub parity: u32,
    pub stops: u32,
    pub flow: u32,
    pub latency: u32,
    pub xon: u8,
    pub xoff: u8,
    pub acquired: bool,
    pub active: bool,
}

#[repr(u8)]
pub enum Status {
    Ready,
    Closed,
    Wait,
}

#[repr(u8)]
pub enum Action {
    Done,
    Closed,
    WakeWorker,
}

impl Session {
    pub fn initialize(&mut self) -> u32 {
        self.baud = 3_000_000;
        self.bits = 16;
        self.parity = 1;
        self.stops = 2;
        self.xon = 0x11;
        self.xoff = 0x13;
        IDLE | state::RX_EMPTY
    }

    pub fn open(&self) -> bool {
        self.acquired && self.active
    }

    pub fn watch(&self, flags: u32, desired: u32, mask: u32) -> Status {
        if !self.open() {
            Status::Closed
        } else if mask & !(desired ^ flags) != 0 {
            Status::Ready
        } else {
            Status::Wait
        }
    }

    pub fn next(&self, received: u32) -> u32 {
        if self.open() && received != 0 {
            event::VALID_DATA_BYTE
        } else {
            event::END_OF_QUEUE
        }
    }

    pub fn request(&self, event: u32, rx: u32, tx: u32) -> u32 {
        match event {
            event::ACTIVE => u32::from(self.active),
            event::TX_SIZE => TX as u32,
            event::RX_SIZE => RX as u32,
            event::TX_AVAILABLE => (TX as u32).saturating_sub(tx),
            event::RX_AVAILABLE => rx,
            event::DATA_RATE | event::RX_DATA_RATE => self.baud << 1,
            event::DATA_SIZE | event::RX_DATA_SIZE => self.bits,
            event::DATA_INTEGRITY | event::RX_DATA_INTEGRITY => self.parity,
            event::STOP_BITS | event::RX_STOP_BITS => self.stops,
            event::FLOW_CONTROL => self.flow,
            event::DATA_LATENCY | event::DELAY => self.latency,
            event::XON => u32::from(self.xon),
            event::XOFF => u32::from(self.xoff),
            _ => 0,
        }
    }
}

impl Port<'_> {
    pub fn acquire(&mut self, io: &impl Effects, process: &[u8; 32]) {
        self.session.acquired = true;
        io.select_client(h4::is_bluetool(process));
        // A packet interrupted by more than 100 ms of silence was cut short.
        if io.now().wrapping_sub(*self.last_rx) > 100_000 {
            self.receiver.clear();
        }
        self.discard(io, true, false);
        *self.flags |= state::ACQUIRED;
        io.wake(Channel::State);
    }

    pub fn release(&mut self, io: &impl Effects) -> bool {
        if !self.session.acquired {
            return false;
        }
        self.session.active = false;
        self.session.acquired = false;
        io.select_client(false);
        *self.flags &= !(state::ACQUIRED | state::ACTIVE);
        self.discard(io, true, true);
        true
    }

    pub fn set(&mut self, io: &impl Effects, value: u32, mask: u32) -> bool {
        if !self.session.acquired {
            return false;
        }
        let mask = mask & WRITABLE;
        *self.flags = (*self.flags & !mask) | (value & mask);
        io.wake(Channel::State);
        true
    }

    pub fn execute(&mut self, io: &impl Effects, event: u32, value: u32, bluetool: bool) -> Action {
        let session = &mut self.session;
        if !session.acquired && event != event::ACTIVE {
            return Action::Closed;
        }
        match event {
            event::ACTIVE if value != 0 => {
                session.active = true;
                *self.flags = (*self.flags | state::ACTIVE | IDLE) & !state::TX_BUSY;
                return Action::WakeWorker;
            }
            event::ACTIVE => {
                session.active = false;
                *self.flags &= !(state::ACTIVE | state::TX_BUSY);
                io.wake(Channel::State);
                io.wake(Channel::Rx);
                io.wake(Channel::Tx);
            }
            event::TX_FLUSH => self.discard(io, false, true),
            event::RX_FLUSH => {
                self.pump(io, bluetool, true);
                self.discard(io, true, false);
            }
            // The reported line settings are in half units. UARTA stays at 3 Mbps 8N1 + AFE.
            event::DATA_RATE | event::RX_DATA_RATE if value != 0 => session.baud = value >> 1,
            event::DATA_SIZE | event::RX_DATA_SIZE => session.bits = value,
            event::DATA_INTEGRITY | event::RX_DATA_INTEGRITY => session.parity = value,
            event::STOP_BITS | event::RX_STOP_BITS => session.stops = value,
            event::FLOW_CONTROL => session.flow = value,
            event::DATA_LATENCY | event::DELAY => session.latency = value,
            event::XON => session.xon = value as u8,
            event::XOFF => session.xoff = value as u8,
            _ => {}
        }
        Action::Done
    }
}
