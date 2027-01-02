// SPDX-License-Identifier: MIT
//! Clock and stream ownership from drivers/audio/hdmi_audio_bcm2712.cpp at cec6be16.
#![forbid(unsafe_code)]

use super::diagnostics;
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
    pub ring_valid: bool,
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

#[derive(Default)]
pub struct Report {
    pub hotplug: u32,
    pub scheduler: u32,
    pub tmds: u32,
    pub fault: Fault,
}

pub enum Action {
    Stop,
    Transport,
    Confirm,
    Rollback,
}

pub enum Finish {
    Complete,
    Failed,
    Pinned,
    Pending,
}

/// From hdmi_audio_bcm2712.cpp at 1a768668. Keep the display lock held
/// through both log outputs and read the running snapshot only afterward.
pub fn finish_launch(
    io: &impl Registers,
    session: &mut Session,
    request: &Request,
    started: Start,
    report: &Report,
    running: impl FnOnce() -> Running,
) -> bool {
    diagnostics::start(io, session, request, &started, report);
    let action = match started {
        Start::Blocked => return false,
        Start::Active => Action::Confirm,
        _ => Action::Rollback,
    };
    Playback::new(io, running()).finish(session, request.config, action)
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
        if session.ungated && self.link.active() {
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
            diagnostics::mai_busy(self.link.io, control);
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

    /// From hdmi_audio_bcm2712.cpp at 10f145cd and 929b1267. The owner holds
    /// the display lock through launch, logging and the final decision.
    pub fn launch(
        &self,
        session: &mut Session,
        request: &Request,
        sink: impl FnOnce() -> LpcmRates,
        capture: impl FnOnce(Running),
        prime: impl FnOnce(&Plan) -> bool,
        report: &mut Report,
    ) -> Start {
        if session.owned || session.dma_stuck || !request.ring_valid {
            return Start::Blocked;
        }
        if !self.begin(session) {
            return Start::Cancelled;
        }
        if !super::notifications::ready(request.state) {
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

    pub fn finish(&self, session: &mut Session, config: u32, action: Action) -> bool {
        let result = self.settle(session, config, action);
        diagnostics::finish(self.link.io, &result);
        matches!(result, Finish::Complete | Finish::Pending)
    }

    /// A success message precedes the last generation check. If that check
    /// fails, roll back the newly acquired stream just like a failed launch.
    /// Blocked attempts never reach this point or disturb an existing owner.
    fn settle(&self, session: &mut Session, config: u32, action: Action) -> Finish {
        if matches!(action, Action::Confirm) && self.link.current() {
            return Finish::Complete;
        }
        let rollback = matches!(action, Action::Confirm | Action::Rollback);
        if rollback && !session.owned {
            return Finish::Failed;
        }
        if session.owned {
            dma::stop(self.link.io, config, &mut session.dma_stuck);
        }
        let returned = self.finish_packet_return(session);
        if session.owned {
            session.owned = false;
            if session.dma_stuck {
                return Finish::Pinned;
            }
        }
        if session.dma_stuck || rollback {
            return Finish::Failed;
        }
        if returned {
            return Finish::Complete;
        }
        // The timer is already cancelled for a transport-only stop. An
        // inactive packet may be returned on a later start or stop.
        if matches!(action, Action::Transport)
            && session.slot.loan.pending()
            && (session.slot.enable_only || session.slot.quiesced)
        {
            return Finish::Pending;
        }
        Finish::Failed
    }
}
