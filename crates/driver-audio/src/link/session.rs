// SPDX-License-Identifier: MIT
//! Clock and stream ownership from drivers/audio/hdmi_audio_bcm2712.cpp at cec6be16.
#![forbid(unsafe_code)]

use super::packet::Slot;
use super::{Bank, CONTROL, Playback, Register, Registers, dma};

const GATE: Register = Register::new(Bank::Clock, 0x08);
const MAI_ENABLE: u32 = 1 << 3;

#[repr(C)]
pub struct Session {
    pub slot: Slot,
    pub owned: bool,
    pub ungated: bool,
    pub dma_stuck: bool,
}

#[repr(u32)]
pub enum Acquire {
    Ready = 0,
    LinkChanged = 1,
    Cancelled = 2,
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
    pub fn begin(&self, session: &mut Session) -> bool {
        if !self.finish_packet_return(session) {
            return false;
        }
        session.slot.armed = false;
        session.slot.quiesced = false;
        session.slot.enable_only = false;
        true
    }

    pub fn acquire(&self, session: &mut Session) -> Acquire {
        if !self.connected() {
            return Acquire::LinkChanged;
        }
        if !self.enable_clock(session) {
            return Acquire::Cancelled;
        }
        let control = self.link.io.read(CONTROL);
        if control & MAI_ENABLE != 0 {
            self.link.io.mai_busy(control);
            self.restore_clock(session);
            return Acquire::Cancelled;
        }
        if !self.take_slot(&mut session.slot) {
            self.restore_clock(session);
            return Acquire::Cancelled;
        }
        session.owned = true;
        Acquire::Ready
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
