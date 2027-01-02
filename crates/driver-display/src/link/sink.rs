// SPDX-License-Identifier: MIT
//! Per-port SCDC handshake from drivers/display/sink_handshake.hpp at 5466c56a.
//! Retry and delay order follow native/sink.hpp at 6799de16.
#![forbid(unsafe_code)]

use super::completion::Bus;
use super::{Rate, classify};

#[repr(C)]
#[derive(Default)]
pub struct State {
    pub pending: bool,
    pub clear: bool,
    pub completed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Done,
    Prepare,
    Live,
    Retire,
}

/// A write number starts at one. A finished phase reports the number attempted.
pub struct Step {
    pub phase: Phase,
    pub writes: u8,
    pub delay_ms: u8,
    pub offset: u8,
    pub value: u8,
    pub success: bool,
}

impl Step {
    fn done(writes: u8, success: bool) -> Self {
        Self {
            phase: Phase::Done,
            writes,
            delay_ms: 0,
            offset: 0,
            value: 0,
            success,
        }
    }
}

impl State {
    /// The HDMI lock stays held through every sleep and DDC transfer.
    /// Each attempt obtains a fresh snapshot of the port's cached mapping.
    pub fn run(&mut self, io: &impl Bus, port: u32, phase: Phase, hz: u32) -> bool {
        let high = phase == Phase::Prepare;
        let mut step = self.step(phase, hz.into(), high, 0, false);
        while step.phase != Phase::Done {
            if step.delay_ms != 0 {
                io.sleep_ms(step.delay_ms.into());
            }
            let acknowledged = io.scdc_write(port, step.offset, step.value);
            step = self.step(step.phase, hz.into(), high, step.writes, acknowledged);
        }
        step.success
    }

    /// Start a phase with zero writes, then resume it with each transport ACK.
    /// High-rate preparation leaves a live attempt pending even after an ACK.
    pub fn step(
        &mut self,
        mut phase: Phase,
        hz: u64,
        high_supported: bool,
        writes: u8,
        acknowledged: bool,
    ) -> Step {
        if writes == 0 {
            if phase == Phase::Prepare {
                match classify(hz) {
                    Rate::Ordinary => phase = Phase::Retire,
                    Rate::High if high_supported => {
                        self.clear = true;
                        self.pending = true;
                        self.completed = false;
                    }
                    _ => return Step::done(0, false),
                }
            }
            match phase {
                Phase::Live if !self.pending => return Step::done(0, false),
                Phase::Live => self.pending = false,
                Phase::Retire => {
                    self.pending = false;
                    if !self.clear {
                        self.completed = true;
                        return Step::done(0, true);
                    }
                }
                _ => {}
            }
        }

        // TMDS_Config at 0x20. High sets scrambling and the 1:40 clock ratio.
        let (value, limit, interval) = match phase {
            Phase::Prepare => (3, 3, 6),
            Phase::Live => (3, 6, 12),
            Phase::Retire => (0, 3, 6),
            Phase::Done => return Step::done(writes, false),
        };
        if writes < limit && (writes == 0 || !acknowledged) {
            return Step {
                phase,
                writes: writes + 1,
                delay_ms: writes * interval,
                offset: 0x20,
                value,
                success: false,
            };
        }
        if phase == Phase::Retire {
            self.clear = !acknowledged;
        }
        if phase != Phase::Prepare {
            self.completed = acknowledged;
        }
        Step::done(writes, acknowledged)
    }
}
