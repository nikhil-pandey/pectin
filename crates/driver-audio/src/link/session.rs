// SPDX-License-Identifier: MIT
//! Clock and stream ownership from drivers/audio/hdmi_audio_bcm2712.cpp at cec6be16.
#![forbid(unsafe_code)]

use super::dma::{self, Fault, Start};
use super::packet::Slot;
use super::{Bank, CONTROL, Link, MODE_ACTIVE, Playback, Register, Registers, Running};
use crate::format::StreamFormat;
use crate::sink::LpcmRates;
use crate::stream::{Plan, Status};
use crate::transport::{Dma, Ring};

const GATE: Register = Register::new(Bank::Clock, 0x08);
const MAI_ENABLE: u32 = 1 << 3;

#[repr(C)]
pub struct Session {
    pub slot: Slot,
    pub owned: bool,
    pub ungated: bool,
    pub dma_stuck: bool,
}

#[repr(C)]
pub struct Request {
    pub state: u32,
    pub revision: u32,
    pub gate_mask: u32,
    pub config: u32,
    pub format: StreamFormat,
    pub physical: u64,
    pub fifo: u64,
    pub dreq: u32,
    pub interrupt: bool,
}

impl Request {
    pub fn configure(&self, ring: &Ring, plan: &Plan) -> Dma {
        ring.configure(plan.iec_rate, plan.word_length, self.format.channels);
        Dma {
            physical: self.physical,
            fifo: self.fifo,
            request: self.dreq,
            interrupt: self.interrupt,
        }
    }
}

#[repr(C)]
#[derive(Default)]
pub struct Report {
    pub hotplug: u32,
    pub scheduler: u32,
    pub tmds: u32,
    pub fault: Fault,
}

#[repr(u32)]
pub enum Stop {
    Complete = 0,
    Failed = 1,
    Pinned = 2,
    Pending = 3,
}

impl<R: Registers> Playback<'_, R> {
    fn enable_clock(&self, session: &mut Session) -> bool {
        let gate = self.link.io.read(GATE);
        if !self.link.current() {
            return false;
        }
        // Active low. Only re-close a gate opened by this stream.
        session.ungated = gate & self.gate_mask != 0;
        if session.ungated {
            self.link.io.write(GATE, gate & !self.gate_mask);
        }
        if self.link.current() {
            return true;
        }
        session.ungated = false;
        false
    }

    fn restore_clock(&self, session: &mut Session) {
        if session.ungated && self.link.state & 3 == 1 && self.link.active() {
            let gate = self.link.io.read(GATE);
            if self.link.current() {
                self.link.io.write(GATE, gate | self.gate_mask);
            }
        }
        session.ungated = false;
    }

    fn finish_packet_return(&self, session: &mut Session) -> bool {
        if !session.slot.loan.pending() {
            return true;
        }
        if !self.return_slot(&mut session.slot, session.owned) {
            return false;
        }
        self.restore_clock(session);
        true
    }

    /// Resolve the previous stream before the owner replaces its clock snapshot.
    fn begin(&self, session: &mut Session) -> bool {
        if !self.finish_packet_return(session) {
            return false;
        }
        session.slot.armed = false;
        session.slot.quiesced = false;
        session.slot.enable_only = false;
        true
    }

    fn acquire(&self, session: &mut Session) -> Result<(), Start> {
        if !self.connected() {
            return Err(Start::LinkChanged);
        }
        if !self.enable_clock(session) {
            return Err(Start::Cancelled);
        }
        let control = self.link.io.read(CONTROL);
        if control & MAI_ENABLE != 0 {
            self.link.io.mai_busy(control);
            self.restore_clock(session);
            return Err(Start::Cancelled);
        }
        if !self.take_slot(&mut session.slot) {
            self.restore_clock(session);
            return Err(Start::Cancelled);
        }
        session.owned = true;
        Ok(())
    }

    /// From hdmi_audio_bcm2712.cpp at 10f145cd. The owner holds the display
    /// lock and checks stream ownership and DMA buffer validity before entry.
    /// It logs the outcome before the final generation check or rollback.
    pub fn launch(
        &self,
        session: &mut Session,
        request: &Request,
        sink: impl FnOnce() -> LpcmRates,
        capture: impl FnOnce(Running),
        prime: impl FnOnce(&Plan) -> bool,
        report: &mut Report,
    ) -> Start {
        if !self.begin(session) {
            return Start::Cancelled;
        }
        if request.state & 3 != 1 {
            return Start::Sink;
        }
        let link = Link {
            io: self.link.io,
            state: request.state,
        };
        let Some(probe) = link.probe() else {
            return Start::Cancelled;
        };
        if probe.hotplug & 1 == 0 || probe.scheduler & MODE_ACTIVE == 0 {
            report.hotplug = probe.hotplug;
            report.scheduler = probe.scheduler;
            return Start::Inactive;
        }
        if !dma::idle(link.io, Some(&mut report.fault)) {
            return Start::Busy;
        }
        if probe.config & super::packet::ENABLE == 0 {
            return Start::PacketsDisabled;
        }
        // Borrow the result in place. Copying the entire plan into another
        // stack slot pulls in a freestanding memcpy that uses XNU's x18.
        let planned = probe.mode.plan(sink(), request.format, request.revision);
        let plan = match &planned {
            Ok(plan) => plan,
            Err(Status::Unavailable) => return Start::Unavailable,
            Err(Status::Clock) => return Start::Clock,
        };
        let running = Running {
            state: request.state,
            rm: probe.mode.rm,
            vco: probe.mode.vco,
            gate_mask: request.gate_mask,
        };
        capture(running);
        let next = Playback::new(link.io, running);
        if let Err(status) = next.acquire(session) {
            return status;
        }
        if !prime(plan) {
            return Start::Cancelled;
        }
        report.tmds = plan.tmds;
        next.start(
            &mut session.slot,
            plan,
            request.physical,
            request.config,
            &mut report.fault,
        )
    }

    pub fn stop(&self, session: &mut Session, config: u32, transport: bool) -> Stop {
        if session.owned {
            dma::stop(self.link.io, config, &mut session.dma_stuck);
        }
        let returned = self.finish_packet_return(session);
        if session.owned {
            session.owned = false;
            if session.dma_stuck {
                return Stop::Pinned;
            }
        }
        if session.dma_stuck {
            return Stop::Failed;
        }
        if returned {
            return Stop::Complete;
        }
        // The timer is already cancelled for a transport-only stop. An
        // inactive packet may be returned on a later start or stop.
        if transport
            && session.slot.loan.pending()
            && (session.slot.enable_only || session.slot.quiesced)
        {
            return Stop::Pending;
        }
        Stop::Failed
    }
}
