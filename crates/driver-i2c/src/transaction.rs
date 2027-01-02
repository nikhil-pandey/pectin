//! DW I²C sequencing from drivers/i2c/transaction.hpp and transfer replies from
//! drivers/gpio/header.cpp. Register offsets, control bits and timing fields
//! follow drivers/i2c/designware.hpp at d1d7cff2.
#![forbid(unsafe_code)]

use core::mem::MaybeUninit;

use pectin_driver_i2c_timing as timing;

#[repr(i32)]
#[derive(PartialEq, Eq)]
pub enum Result {
    Success = 0,
    NoDevice = 1,
    Failed = 2,
}

#[repr(C)]
pub struct Transfer {
    pub status: Result,
    pub hz: u32,
    pub count: u32,
}

impl Transfer {
    pub const FAILED: Self = Self {
        status: Result::Failed,
        hz: 0,
        count: 0,
    };
}

#[repr(u32)]
pub enum Register {
    Control = 0x00,
    Target = 0x04,
    DataCommand = 0x10,
    StandardHigh = 0x14,
    StandardLow = 0x18,
    FastHigh = 0x1c,
    FastLow = 0x20,
    InterruptMask = 0x30,
    RawInterrupt = 0x34,
    RxThreshold = 0x38,
    TxThreshold = 0x3c,
    ClearInterrupt = 0x40,
    Enable = 0x6c,
    Status = 0x70,
    SdaHold = 0x7c,
    AbortSource = 0x80,
    EnableStatus = 0x9c,
    SpikeLength = 0xa0,
}

use Register::*;

const MASTER: u32 = 1;
const STANDARD_SPEED: u32 = 1 << 1;
const FAST_SPEED: u32 = 2 << 1;
const RESTART_ENABLED: u32 = 1 << 5;
const SLAVE_DISABLED: u32 = 1 << 6;

const READ: u32 = 1 << 8;
const STOP: u32 = 1 << 9;
const RESTART: u32 = 1 << 10;

const ACTIVE: u32 = 1;
const TX_NOT_FULL: u32 = 1 << 1;
const RX_NOT_EMPTY: u32 = 1 << 3;

const FIFO_ERRORS: u32 = 0x0b;
const RX_FULL: u32 = 1 << 2;
const TX_EMPTY: u32 = 1 << 4;
const TX_ABORT: u32 = 1 << 6;
const STOP_DETECTED: u32 = 1 << 9;

pub trait Bus {
    fn read(&self, reg: Register) -> u32;
    fn write(&self, reg: Register, value: u32);
    fn time(&self, delta: u64) -> u64;
    fn wait(&self, mask: u32, remaining: u64);
}

fn enable(bus: &impl Bus, value: u32) -> bool {
    bus.write(Enable, value);
    let end = bus.time(2_000);
    loop {
        if bus.read(EnableStatus) & 1 == value {
            return true;
        }
        if bus.time(0) >= end {
            return false;
        }
    }
}

fn run(bus: &impl Bus, tx: &[u8], rx: &mut [MaybeUninit<u8>]) -> Result {
    let writes = tx.len() as u32;
    let reads = rx.len() as u32;
    let total = writes.wrapping_add(reads);
    let end = bus.time(25_000 + u64::from(total.wrapping_mul(100)));
    let mut sent = 0;
    let mut got = 0;
    loop {
        let flags = bus.read(RawInterrupt);
        if flags & TX_ABORT != 0 {
            // Capture a 7-bit address NACK before clearing the interrupt.
            return if bus.read(AbortSource) & 1 != 0 {
                Result::NoDevice
            } else {
                Result::Failed
            };
        }
        if flags & FIFO_ERRORS != 0 {
            return Result::Failed;
        }
        let status = bus.read(Status);
        let mut progress = false;
        if status & RX_NOT_EMPTY != 0 && got < reads {
            let Some(slot) = rx.get_mut(got as usize) else {
                return Result::Failed;
            };
            slot.write(bus.read(DataCommand) as u8);
            got += 1;
            progress = true;
        }
        if flags & STOP_DETECTED != 0 {
            return if sent == total && got == reads {
                Result::Success
            } else {
                Result::Failed
            };
        }
        // Keep at most one read outstanding, independent of RX FIFO depth.
        let outstanding = sent > writes.wrapping_add(got);
        if status & TX_NOT_FULL != 0 && sent < total && !outstanding {
            let mut command = if sent < writes {
                let Some(&byte) = tx.get(sent as usize) else {
                    return Result::Failed;
                };
                u32::from(byte)
            } else {
                READ
            };
            if writes != 0 && sent == writes {
                command |= RESTART;
            }
            sent += 1;
            if sent == total {
                command |= STOP;
            }
            bus.write(DataCommand, command);
            progress = true;
        }
        if !progress {
            let mut mask = TX_ABORT | STOP_DETECTED | FIFO_ERRORS;
            if got < reads && outstanding {
                mask |= RX_FULL;
            } else if sent < total && status & TX_NOT_FULL == 0 {
                mask |= TX_EMPTY;
            }
            let now = bus.time(0);
            if now >= end {
                return Result::Failed;
            }
            bus.wait(mask, end - now);
        }
        if bus.time(0) >= end {
            return Result::Failed;
        }
    }
}

pub fn transfer(
    bus: &impl Bus,
    clock: u32,
    rate: u32,
    address: u32,
    tx: &[u8],
    rx: &mut [MaybeUninit<u8>],
) -> Transfer {
    if clock == 0
        || !matches!(rate, 100_000 | 400_000)
        || !(8..=0x77).contains(&address)
        || (tx.is_empty() && rx.is_empty())
        || bus.read(Status) & ACTIVE != 0
        || !enable(bus, 0)
    {
        return Transfer::FAILED;
    }
    let fast = rate == 400_000;
    let timing = timing::compute(clock, fast);
    let speed = if fast { FAST_SPEED } else { STANDARD_SPEED };
    bus.write(InterruptMask, 0);
    bus.write(RxThreshold, 0);
    bus.write(TxThreshold, 0);
    bus.write(Control, MASTER | SLAVE_DISABLED | RESTART_ENABLED | speed);
    bus.write(if fast { FastHigh } else { StandardHigh }, timing.hcnt);
    bus.write(if fast { FastLow } else { StandardLow }, timing.lcnt);
    bus.write(SpikeLength, timing.spklen);
    bus.write(SdaHold, timing.sda_hold);
    bus.write(Target, address);
    bus.read(ClearInterrupt);

    let result = if enable(bus, 1) {
        run(bus, tx, rx)
    } else {
        Result::Failed
    };
    bus.write(InterruptMask, 0);
    if result == Result::Failed && bus.read(EnableStatus) & 1 != 0 {
        // Abort a stalled master before disabling.
        bus.write(Enable, 3);
        let end = bus.time(2_000);
        while bus.read(Enable) & 2 != 0 && bus.time(0) < end {}
    }
    let disabled = enable(bus, 0);
    bus.read(ClearInterrupt);
    if !disabled {
        return Transfer::FAILED;
    }
    // A STOP with all reads complete and the controller disabled is required
    // before reporting any received bytes. A write-only transfer reports zero.
    match result {
        Result::Success => Transfer {
            status: result,
            hz: rate,
            count: rx.len() as u32,
        },
        _ => Transfer {
            status: result,
            ..Transfer::FAILED
        },
    }
}
