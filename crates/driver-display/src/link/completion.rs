// SPDX-License-Identifier: MIT
//! Transmitter startup and confirmation from drivers/display/{output_completion,
//! packet_transfer,ordered_ops,word_wait,startup_report}.hpp at 8e44528e.
//! HDMI settings and register sequences retain Cam396's Project Malum credit.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

use super::pipeline::Region;
use super::{AviImage, Plan, Raster, phy, pipeline, startup};
use crate::hdr;

pub trait Bus: phy::Bus {
    fn hdmi(&self) -> impl Region;
    fn dvp(&self) -> impl Region;
    fn valve(&self) -> impl Region;
    fn csc(&self) -> impl Region;
    fn video(&self) -> impl Region;
    fn packet(&self) -> impl Region;
    fn separate_packet_bank(&self) -> bool;
    fn unconfirmed_hdr(&self, port: u32);
}

#[repr(C)]
pub struct Start<'a> {
    pub plan: &'a Plan,
    pub image: &'a Raster,
    pub frame: &'a AviImage,
    pub waits: &'a mut Waits,
    pub port: u32,
    pub hdmi: bool,
    pub hpositive: bool,
    pub vpositive: bool,
    pub hdr_peak: u8,
}

#[repr(C)]
pub struct Waits {
    pub checked: u8,
    pub expired: u8,
}

impl Waits {
    const VALVE_STOP: u8 = 1;
    const SCHEDULER: u8 = 2;
    const AVI_IDLE: u8 = 4;
    const AVI_ACTIVE: u8 = 8;
    const ALIGNMENT: u8 = 16;

    fn record(&mut self, check: u8, matched: bool) {
        self.checked |= check;
        if !matched {
            self.expired |= check;
        }
    }

    // Every required wait, including the earlier valve stop, must have
    // matched. Confirmation alone never releases either scanout buffer.
    fn confirmed(&self, hdmi: bool) -> bool {
        let mut required = Self::VALVE_STOP | Self::SCHEDULER | Self::ALIGNMENT;
        if hdmi {
            required |= Self::AVI_IDLE | Self::AVI_ACTIVE;
        }
        self.checked == required && self.expired == 0
    }
}

// Sample immediately, then once per millisecond up to and including the
// deadline. Only sampled checks contribute to the startup report.
fn poll(
    io: &impl Bus,
    core: &impl Region,
    offset: u32,
    mask: u32,
    expected: u32,
    milliseconds: u32,
    report: Option<(&mut Waits, u8)>,
) -> bool {
    let mut matched = false;
    for elapsed in 0..=milliseconds {
        if elapsed != 0 {
            io.sleep_ms(1);
        }
        let Some(word) = core.read(offset) else {
            return false;
        };
        if word & mask == expected {
            matched = true;
            break;
        }
    }
    if let Some((waits, check)) = report {
        waits.record(check, matched);
    }
    matched
}

fn schedule(io: &impl Bus, core: &impl Region, hdmi: bool, waits: &mut Waits) -> bool {
    const CONTROL: u32 = 0xe8;
    const ACTIVE: u32 = 1 << 1;
    core.replace::<CONTROL, 1>(u32::from(hdmi))
        && poll(
            io,
            core,
            CONTROL,
            ACTIVE,
            if hdmi { ACTIVE } else { 0 },
            200,
            Some((waits, Waits::SCHEDULER)),
        )
}

fn publish<const OFFSET: u32, const MASK: u32>(
    io: &impl Bus,
    core: &impl Region,
    frame: &AviImage,
    mut waits: Option<&mut Waits>,
) -> bool {
    const CONFIG: u32 = 0xc4;
    const STATUS: u32 = 0xcc;
    const ENABLE: u32 = 1 << 16;
    let packet = io.packet();
    if !core.replace::<CONFIG, ENABLE>(ENABLE)
        || !io.separate_packet_bank()
        || !core.valid()
        || !packet.valid()
        || !core.replace::<CONFIG, MASK>(0)
        || !poll(
            io,
            core,
            STATUS,
            MASK,
            0,
            50,
            waits.as_deref_mut().map(|w| (w, Waits::AVI_IDLE)),
        )
    {
        return false;
    }
    packet.store::<OFFSET, _>(frame);
    core.replace::<CONFIG, MASK>(MASK)
        && poll(
            io,
            core,
            STATUS,
            MASK,
            MASK,
            50,
            waits.map(|w| (w, Waits::AVI_ACTIVE)),
        )
}

fn align_fifo(io: &impl Bus, core: &impl Region, waits: &mut Waits) -> bool {
    const CONTROL: u32 = 0x7c;
    const RECENTER: u32 = 1 << 6;
    const DONE: u32 = 1 << 14;
    let Some(initial) = core.read(CONTROL) else {
        return false;
    };
    // Both pairs use the same initial snapshot. Only a subsequent poll
    // counts, even if the initial sample already had the done bit set.
    let base = initial & (0xefff & !RECENTER);
    core.write(CONTROL, base);
    core.write(CONTROL, base | RECENTER);
    io.sleep_ms(2);
    core.write(CONTROL, base);
    core.write(CONTROL, base | RECENTER);
    poll(
        io,
        core,
        CONTROL,
        DONE,
        DONE,
        10,
        Some((waits, Waits::ALIGNMENT)),
    )
}

pub fn program(io: &impl Bus, start: Option<&mut Start<'_>>) -> bool {
    let Some(start) = start else {
        return phy::program(io, None);
    };
    let core = io.hdmi();
    let valve = io.valve();
    if start.port >= 2
        || !phy::program(io, Some(start.plan))
        || !pipeline::program(
            &core,
            &io.dvp(),
            &valve,
            &io.csc(),
            start.image,
            start.hdr_peak != 0,
        )
        || !valve.replace::<4, 1>(1)
    {
        return false;
    }

    let video = io.video();
    let offset = 0x44 + 4 * start.port;
    let Some(old) = video.read(offset) else {
        return false;
    };
    let word = startup(old, start.hpositive, start.vpositive);
    video.write(offset, word);
    video.write(offset, word & !(1 << 18)); // Unblank the output.
    if !schedule(io, &core, start.hdmi, start.waits) {
        return false;
    }

    // Each packet occupies nine words. An unconfirmed HDR packet is logged
    // before attempting AVI and does not change the required waits.
    if start.hdr_peak != 0 {
        let mut frame = [0; 9];
        hdr::infoframe(start.hdr_peak, &mut frame);
        if !publish::<{ 7 * 36 }, { 1 << 7 }>(io, &core, &frame, None) {
            io.unconfirmed_hdr(start.port);
        }
    }
    if start.hdmi && !publish::<{ 2 * 36 }, { 1 << 2 }>(io, &core, start.frame, Some(start.waits)) {
        return false;
    }
    align_fifo(io, &core, start.waits) && start.waits.confirmed(start.hdmi)
}
