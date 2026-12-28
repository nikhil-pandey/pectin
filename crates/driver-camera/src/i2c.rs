//! Polling DesignWare master used by CAM0 and CAM1. The expansion header has
//! a different interrupt-driven transaction contract. Both use the same
//! SCL timing from driver-i2c through drivers/i2c/designware.hpp.
#![forbid(unsafe_code)]

use crate::capture::Bus;

#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok = 0,
    BusNotReady = 1,
    InvalidArg = 2,
    TxAbort = 3,
    Timeout = 4,
}

#[repr(C)]
pub struct Timing {
    pub hcnt: u32,
    pub lcnt: u32,
    pub spike: u32,
    pub hold: u32,
}

#[repr(C)]
pub struct State {
    pub standard: Timing,
    pub fast: Timing,
    pub last_abort: u32,
    pub address: u8,
    pub fast_mode: bool,
}

const CONTROL: u32 = 0x00;
const TARGET: u32 = 0x04;
const DATA_COMMAND: u32 = 0x10;
const INTERRUPT_MASK: u32 = 0x30;
const RAW_INTERRUPT: u32 = 0x34;
const CLEAR_INTERRUPT: u32 = 0x40;
const CLEAR_ABORT: u32 = 0x54;
const ENABLE: u32 = 0x6c;
const STATUS: u32 = 0x70;
const ABORT_SOURCE: u32 = 0x80;
const ENABLE_STATUS: u32 = 0x9c;
const TX_ABORT: u32 = 1 << 6;
const TX_NOT_FULL: u32 = 1 << 1;
const TX_EMPTY: u32 = 1 << 2;
const RX_NOT_EMPTY: u32 = 1 << 3;
const ACTIVE: u32 = 1 | (1 << 5);
const READ: u32 = 1 << 8;
const STOP: u32 = 1 << 9;
const RESTART: u32 = 1 << 10;

pub struct Master<'a, B> {
    pub bus: &'a B,
    pub state: &'a mut State,
}

impl<B: Bus> Master<'_, B> {
    fn enable(&self, value: u32) -> bool {
        self.bus.write(ENABLE, value);
        for _ in 0..100 {
            if self.bus.read(ENABLE_STATUS) & 1 == value {
                return true;
            }
            self.bus.delay(25);
        }
        false
    }

    pub fn init(&mut self, fast_mode: bool) -> bool {
        if !self.enable(0) {
            return false;
        }
        let speed = if fast_mode { 4 } else { 2 };
        let control = 1 | (1 << 6) | (1 << 5) | speed;
        self.bus.write(INTERRUPT_MASK, 0);
        self.bus.write(CONTROL, control);
        self.bus.write(0x14, self.state.standard.hcnt);
        self.bus.write(0x18, self.state.standard.lcnt);
        self.bus.write(0x1c, self.state.fast.hcnt);
        self.bus.write(0x20, self.state.fast.lcnt);
        self.bus.write(0xa0, self.state.fast.spike);
        self.bus.write(0x7c, self.state.fast.hold);
        self.bus.read(CLEAR_INTERRUPT);
        self.state.last_abort = 0;
        self.state.address = 0xff;
        self.state.fast_mode = fast_mode;
        true
    }

    fn select(&mut self, address: u8) -> bool {
        if self.state.address == address && self.bus.read(ENABLE_STATUS) & 1 != 0 {
            return true;
        }
        if !self.enable(0) {
            return false;
        }
        self.bus.write(TARGET, address.into());
        if !self.enable(1) {
            return false;
        }
        self.state.address = address;
        true
    }

    fn wait(&self, attempts: u32, ready: impl Fn(u32) -> bool) -> bool {
        for _ in 0..attempts {
            if self.bus.read(RAW_INTERRUPT) & TX_ABORT != 0 {
                return false;
            }
            if ready(self.bus.read(STATUS)) {
                return true;
            }
            self.bus.delay(10);
        }
        false
    }

    fn aborted(&mut self) -> bool {
        if self.bus.read(RAW_INTERRUPT) & TX_ABORT == 0 {
            return false;
        }
        self.state.last_abort = self.bus.read(ABORT_SOURCE);
        self.bus.read(CLEAR_ABORT);
        true
    }

    fn recover(&mut self, aborted: bool) -> Status {
        let source = self.state.last_abort;
        self.enable(0);
        self.bus.read(CLEAR_INTERRUPT);
        self.state.address = 0xff;
        self.init(self.state.fast_mode);
        self.state.last_abort = source;
        if aborted {
            Status::TxAbort
        } else {
            Status::Timeout
        }
    }

    pub fn transfer(&mut self, address: u8, tx: &[u8], rx: &mut [u8]) -> Status {
        if address > 0x7f || (tx.is_empty() && rx.is_empty()) {
            return Status::InvalidArg;
        }
        if !self.select(address) {
            return Status::BusNotReady;
        }
        self.bus.read(CLEAR_INTERRUPT);
        self.state.last_abort = 0;

        for (index, &byte) in tx.iter().enumerate() {
            if !self.wait(2000, |status| status & TX_NOT_FULL != 0) {
                let aborted = self.aborted();
                return self.recover(aborted);
            }
            let mut command = u32::from(byte);
            if rx.is_empty() && index + 1 == tx.len() {
                command |= STOP;
            }
            self.bus.write(DATA_COMMAND, command);
        }
        let count = rx.len();
        let mut issued = 0;
        for byte in rx {
            let mut spins = 0;
            loop {
                if self.aborted() {
                    return self.recover(true);
                }
                if issued < count && self.bus.read(STATUS) & TX_NOT_FULL != 0 {
                    let mut command = READ;
                    if issued == 0 && !tx.is_empty() {
                        command |= RESTART;
                    }
                    issued += 1;
                    if issued == count {
                        command |= STOP;
                    }
                    self.bus.write(DATA_COMMAND, command);
                }
                if self.bus.read(STATUS) & RX_NOT_EMPTY != 0 {
                    *byte = self.bus.read(DATA_COMMAND) as u8;
                    break;
                }
                self.bus.delay(10);
                spins += 1;
                if spins > 2500 {
                    let aborted = self.aborted();
                    return self.recover(aborted);
                }
            }
        }
        if !self.wait(3000, |status| status & (TX_EMPTY | ACTIVE) == TX_EMPTY) {
            let aborted = self.aborted();
            return self.recover(aborted);
        }
        if self.aborted() {
            Status::TxAbort
        } else {
            Status::Ok
        }
    }

    pub fn byte(&mut self, addr: u8, reg: u16, value: u8) -> Status {
        let [high, low] = reg.to_be_bytes();
        self.transfer(addr, &[high, low, value], &mut [])
    }

    pub fn word(&mut self, addr: u8, reg: u16, value: u16) -> Status {
        let [high, low] = reg.to_be_bytes();
        let [first, second] = value.to_be_bytes();
        self.transfer(addr, &[high, low, first, second], &mut [])
    }
}
