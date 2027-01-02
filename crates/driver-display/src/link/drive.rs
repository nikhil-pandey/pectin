// SPDX-License-Identifier: MIT
//! Locked modeset execution from drivers/display/{display_session,output_engine,
//! paired_start,receiver_gate}.hpp at 67c66f0e. The caller has mapped the ports,
//! validated the targets and, for a single change, delivered any notification.
//! HDMI settings retain Cam396's Project Malum credit.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

use super::completion::{self, Bus, ModeSetResult, Start};
use super::pipeline::Region;
use super::selection::{self, Setup};
use super::{AviImage, Plan, Plane, Raster, Rates, channel, clocks, sink};
use crate::modes::Timing;
use pectin_platform_mailbox_channel::Mailbox;

#[repr(C)]
#[derive(Default)]
pub struct Target {
    pub timing: Timing,
    pub address: u64,
    pub stride: u32,
    pub slot: u32,
    pub hdmi: bool,
    pub scdc: bool,
}

impl Target {
    pub fn link_hz(&self) -> u32 {
        let pixel = self.timing.detail.pclk_hz;
        if self.timing.hdr_peak != 0 {
            pixel.wrapping_add(pixel / 4)
        } else {
            pixel
        }
    }
}

#[repr(C)]
#[derive(Default)]
pub struct Values {
    pub image: Raster,
    pub frame: AviImage,
    pub plan: Plan,
    pub plane: Plane,
    pub slot: u32,
    pub high: bool,
}

#[repr(C)]
#[derive(Default)]
pub struct Port {
    pub rate: u32,
    pub sink: sink::State,
    pub firmware: bool,
}

#[repr(C)]
#[derive(Default)]
pub struct Engine {
    pub ports: [Port; 2],
    pub setup: Setup,
    pub chip: u8,
    pub ready: [bool; 2],
}

#[repr(C)]
pub struct Output<'a, B> {
    pub io: Option<&'a B>,
    pub target: &'a Target,
    pub values: &'a Values,
    pub result: &'a mut ModeSetResult,
}

impl Engine {
    pub fn stop(&mut self, io: &impl Bus, port: u32) -> bool {
        let Some(state) = self.ports.get_mut(port as usize) else {
            return false;
        };
        let stopped = completion::program(io, port, self.chip == 0x54, &mut state.sink, None);
        if stopped {
            state.rate = 0;
            state.firmware = false;
        }
        stopped
    }

    fn retire(&mut self, port: u32, output: &mut Output<'_, impl Bus>) -> bool {
        let stopped = output.io.is_some_and(|io| self.stop(io, port));
        output.result.waits.record_stop(stopped);
        stopped
    }

    fn start(&mut self, port: u32, output: &mut Output<'_, impl Bus>) -> bool {
        let Some(state) = self.ports.get_mut(port as usize) else {
            return false;
        };
        let Some(io) = output.io else {
            return false;
        };
        let values = output.values;
        let out = &mut *output.result;
        let timing = &output.target.timing;
        // Once programming starts, only a confirmed stop can drop this demand.
        state.rate = output.target.link_hz();
        let later = self.chip == 0x54;
        if !selection::select(
            io,
            port,
            later,
            &mut self.setup,
            values.slot,
            &values.plane,
            &mut out.hvs_primary,
        ) {
            return false;
        }
        let mut start = Start {
            plan: &values.plan,
            image: &values.image,
            frame: &values.frame,
            output: out,
            hdmi: output.target.hdmi,
            hpositive: timing.h_positive(),
            vpositive: timing.v_positive(),
            hdr_peak: timing.hdr_peak,
            high: values.high,
            acknowledged: false,
            link_hz: state.rate,
        };
        if !completion::program(io, port, later, &mut state.sink, Some(&mut start)) {
            return false;
        }
        let acknowledged = start.acknowledged;
        out.pclk_hz = timing.detail.pclk_hz;
        out.hvs_d0 = later;
        let Some(control) = io.hvs().read(channel(later, port).control0) else {
            return false;
        };
        out.hvs_ctrl0 = control;
        out.ok = !values.high || acknowledged;
        io.report(port, timing, self.chip, out, values.high, acknowledged);
        out.ok
    }

    // A true return means programming began. Only a successful report allows
    // the caller to publish a new mode. Keep earlier effects on any failure.
    pub fn drive<B: Bus>(
        &mut self,
        primary: u32,
        mailbox: &impl Mailbox,
        plan: Rates,
        first: &mut Output<'_, B>,
        second: Option<&mut Output<'_, B>>,
    ) -> bool {
        let Some(second) = second else {
            if self.retire(primary, first) && clocks::apply(mailbox, plan) {
                self.start(primary, first);
            }
            return true;
        };
        let result = paired(plan.first != 0, |stage| match stage {
            Stage::StopSecondary => self.retire(primary ^ 1, second),
            Stage::StopPrimary => self.retire(primary, first),
            Stage::Clocks => clocks::apply(mailbox, plan),
            Stage::StartPrimary => self.start(primary, first),
            Stage::StartSecondary => self.start(primary ^ 1, second),
        });
        if result != Pair::Complete {
            first.result.ok = false;
            second.result.ok = false;
        }
        result != Pair::Rejected
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Pair {
    Rejected,
    Uncertain,
    Complete,
}

pub enum Stage {
    StopSecondary,
    StopPrimary,
    Clocks,
    StartPrimary,
    StartSecondary,
}

pub fn paired(prepared: bool, mut step: impl FnMut(Stage) -> bool) -> Pair {
    if !prepared {
        return Pair::Rejected;
    }
    if !step(Stage::StopSecondary)
        || !step(Stage::StopPrimary)
        || !step(Stage::Clocks)
        || !step(Stage::StartPrimary)
        || !step(Stage::StartSecondary)
    {
        return Pair::Uncertain;
    }
    Pair::Complete
}
