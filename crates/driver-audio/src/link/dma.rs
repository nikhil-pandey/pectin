// SPDX-License-Identifier: MIT
//! DMA10 startup and shutdown from drivers/audio/{stream_transaction.hpp,
//! hdmi_audio_bcm2712.cpp} at 948ecf00. Register fields from dma4_channel.hpp.
#![forbid(unsafe_code)]

use super::packet::Slot;
use super::{Bank, Playback, Poll, Register, Registers, Wait};
use crate::stream::Plan;
use crate::transport::{MAX_BYTES, Ring};

const CS: Register = Register::new(Bank::Dma, 0);
const CB: Register = Register::new(Bank::Dma, 0x04);
const DEBUG: Register = Register::new(Bank::Dma, 0x0c);
const SOURCE: Register = Register::new(Bank::Dma, 0x14);
const SOURCE_INFO: Register = Register::new(Bank::Dma, 0x18);
const ACTIVE: u32 = 1;
const ERROR: u32 = 1 << 10;
const OUTSTANDING: u32 = 1 << 25;
const RESET: u32 = 1 << 23;
const PROTECTION: u32 = 3 << 8;
const _: () = assert!(PROTECTION == 0x300);

#[repr(C)]
#[derive(Default)]
pub struct Fault {
    pub cs: u32,
    pub cb: u32,
    pub debug: u32,
}

#[repr(u32)]
pub enum Start {
    Active = 0,
    Cancelled = 1,
    BeforeMai = 2,
    BeforeDma = 3,
    Timeout = 4,
    Sink = 5,
    Inactive = 6,
    Busy = 7,
    PacketsDisabled = 8,
    Unavailable = 9,
    Clock = 10,
    LinkChanged = 11,
}

pub fn idle(io: &impl Registers, report: Option<&mut Fault>) -> bool {
    let cb = io.read(CB);
    if cb != 0 && report.is_none() {
        return false;
    }
    let cs = io.read(CS);
    if cb == 0 && cs & (ACTIVE | OUTSTANDING | ERROR) == 0 {
        return true;
    }
    if let Some(report) = report {
        *report = Fault {
            cs,
            cb,
            debug: io.read(DEBUG),
        };
    }
    false
}

impl<R: Registers> Playback<'_, R> {
    // The owner has already taken the packet and primed the ring. It logs
    // the result, rechecks the generation on success and rolls back on error.
    pub(super) fn start(
        &self,
        slot: &mut Slot,
        plan: &Plan,
        physical: u64,
        config: u32,
        report: &mut Fault,
    ) -> Start {
        let link = &self.link;
        if !link.current() {
            return Start::Cancelled;
        }
        if !self.connected() {
            return Start::BeforeMai;
        }
        if !link.current()
            || !link.program(plan)
            || !link.current()
            || !self.enable_packet(slot, &plan.info)
            || !link.current()
        {
            return Start::Cancelled;
        }
        if !self.connected() {
            return Start::BeforeDma;
        }
        if !link.current() {
            return Start::Cancelled;
        }
        link.io
            .write(CB, (physical.wrapping_add(MAX_BYTES as u64) >> 5) as u32);
        if !link.current() {
            return Start::Cancelled;
        }
        link.io.write(CS, config | ACTIVE);
        if !link.current() {
            return Start::Cancelled;
        }
        match Wait::Activation(link.state).bits(link.io, CS, ERROR | ACTIVE, ACTIVE) {
            Poll::Exhausted(cs) => {
                let cb = link.io.read(CB);
                let debug = link.io.read(DEBUG);
                *report = Fault { cs, cb, debug };
                Start::Timeout
            }
            Poll::Matched if link.current() => Start::Active,
            _ => Start::Cancelled,
        }
    }
}

pub fn stop(io: &impl Registers, config: u32, stuck: &mut bool) {
    // An empty first descriptor still needs an independent idle check.
    if io.read(CB) != 0 || !idle(io, None) {
        io.write(CS, config);
        Wait::Shutdown.bits(io, CS, OUTSTANDING, 0);
        io.write(CS, PROTECTION);
        let debug = io.read(DEBUG);
        io.write(DEBUG, debug | RESET);
        let cleared = Wait::Shutdown.bits(io, CB, u32::MAX, 0);
        *stuck = !matches!(cleared, Poll::Matched) || !idle(io, None);
    }
}

pub fn frame(io: &impl Registers, ring: &Ring, base: u64) -> Option<u32> {
    if io.read(CS) & (ACTIVE | ERROR) != ACTIVE {
        return None;
    }
    let source = io.read(SOURCE);
    let info = io.read(SOURCE_INFO);
    ring.position(source, info, base)
}
