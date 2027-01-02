// SPDX-License-Identifier: MIT
//! Mode validation from drivers/display/{board_mode,board_clock,board_timing,
//! output_signal,board_planes,display_session}.hpp and hdmi_kms_entrypoints.inc
//! at 521ceb41. Retains Cam396's Project Malum credit for HDMI settings.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

use super::apertures::Mapper;
use super::clocks::{self, Peer};
use super::completion::ModeSetResult;
use super::drive::{Engine, Target, Values};
use super::{AviImage, Axis, Plan, PlaneRequest, Rate, Rates, Request, Storage};
use crate::modes::Timing;
use core::mem::MaybeUninit;
use pectin_platform_mailbox_channel::Mailbox;

pub trait Session: Mapper {
    fn enabled(&self) -> bool;

    #[inline(always)]
    fn avi(&self, timing: &Timing) -> Option<AviImage> {
        super::metadata(
            timing.width,
            timing.height,
            timing.vic,
            timing.hdr_peak != 0,
        )
    }

    #[inline(always)]
    fn plan(&self, hz: u32) -> Plan {
        super::make_plan(hz).unwrap_or_default()
    }
}

#[repr(C)]
pub struct Draft<'a> {
    pub timing: &'a Timing,
    pub target: &'a mut Target,
    pub values: &'a mut Values,
    pub result: &'a mut MaybeUninit<ModeSetResult>,
}

impl Target {
    fn storage(&self) -> Storage {
        Storage {
            address: self.address,
            stride: self.stride,
            slot: self.slot,
            height: self.timing.height,
        }
    }
}

fn raster(timing: &Timing) -> Request {
    let detail = timing.detail;
    Request {
        h: Axis {
            active: timing.width,
            blanking: detail.h_blank,
            front: detail.h_fp,
            sync: detail.h_sw,
        },
        v: Axis {
            active: timing.height,
            blanking: detail.v_blank,
            front: detail.v_fp,
            sync: detail.v_sw,
        },
        hpositive: timing.h_positive(),
        vpositive: timing.v_positive(),
        hz: detail.pclk_hz,
    }
}

impl Draft<'_> {
    // Stage every builder before publishing any part of its register image.
    // Keep a single builder for both paired targets and standalone changes.
    #[inline(never)]
    fn build(
        &mut self,
        io: &impl Session,
        engine: &mut Engine,
        port: u32,
        paired: bool,
    ) -> Option<()> {
        let target = &mut *self.target;
        if paired && target.stride != (u32::from(self.timing.width) * 4 + 63) & !63 {
            return None;
        }
        if !engine.request(io, port) {
            return None;
        }
        // The caller may reuse its timing in the notification callback.
        // Copy the fields separately so a bulk memmove cannot use XNU's x18.
        target.timing.width = self.timing.width;
        target.timing.height = self.timing.height;
        target.timing.refresh = self.timing.refresh;
        target.timing.detail = self.timing.detail;
        target.timing.flags = self.timing.flags;
        target.timing.vic = self.timing.vic;
        target.timing.preferred = self.timing.preferred;
        target.timing.hdr_peak = self.timing.hdr_peak;
        let timing = &target.timing;
        let hz = target.link_hz();
        let capable = target.hdmi && target.scdc;
        if !target.storage().fits() || !super::permits(hz, 0, capable) {
            return None;
        }
        let image = super::raster(&raster(timing), target.address, target.stride)?;
        let frame = if target.hdmi { io.avi(timing)? } else { [0; 9] };
        let high = capable && super::classify(hz.into()) == Rate::High;
        let plan = io.plan(hz);
        if plan.divider == 0 || !super::phy::has_profile(plan.profile) {
            return None;
        }
        let plane = super::plane(&PlaneRequest {
            address: target.address,
            width: timing.width.into(),
            height: timing.height.into(),
            stride: target.stride,
            context: 0xc0c0_c0c0,
            port,
            later: engine.chip == 0x54,
            ten_bits: timing.hdr_peak != 0,
        })?;
        // Write the validated fields in place. Copying a temporary Values
        // pulls in a freestanding memcpy that clobbers XNU's reserved x18.
        self.values.image = image;
        self.values.frame = frame;
        self.values.plan = plan;
        self.values.plane = plane;
        self.values.slot = target.slot % super::LIST_CAPACITY;
        self.values.high = high;
        Some(())
    }
}

// A failed lock still clears every byte of the report. No notification
// or programming access can precede the completed reservation.
pub fn prepare(
    engine: Option<&mut Engine>,
    io: &impl Session,
    mailbox: &impl Mailbox,
    primary: u32,
    first: &mut Draft<'_>,
    second: Option<&mut Draft<'_>>,
) -> Option<Rates> {
    first.result.write(ModeSetResult::default());
    if let Some(second) = second {
        second.result.write(ModeSetResult::default());
        let engine = engine?;
        if primary >= 2
            || !io.enabled()
            || !engine.supported(io)
            || !engine.ports[0].firmware
            || !engine.ports[1].firmware
        {
            return None;
        }
        first.build(io, engine, primary, true)?;
        second.build(io, engine, primary ^ 1, true)?;
        if !super::separate(first.target.storage(), second.target.storage()) {
            return None;
        }
        return clocks::prepare(
            mailbox,
            first.target.link_hz(),
            Peer::Paired,
            second.target.link_hz(),
        );
    }

    let engine = engine?;
    if !io.enabled() {
        return None;
    }
    first.build(io, engine, primary, false)?;
    let other = engine.ports.get((primary ^ 1) as usize)?;
    let peer = if other.firmware {
        Peer::Firmware
    } else if other.rate != 0 {
        Peer::Native
    } else {
        Peer::Untracked
    };
    clocks::prepare(mailbox, first.target.link_hz(), peer, other.rate)
}
