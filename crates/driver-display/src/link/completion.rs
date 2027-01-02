// SPDX-License-Identifier: MIT
//! Transmitter startup and confirmation from drivers/display/{output_completion,
//! packet_transfer,ordered_ops,word_wait,startup_report}.hpp at 8e44528e.
//! Shutdown follows output_engine.hpp, producer_stop.hpp and bounded_sample.hpp at 7f3b66e4.
//! HDMI settings and register sequences retain Cam396's Project Malum credit.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

use super::pipeline::Region;
use super::sink::{Phase, State};
use super::{AviImage, Plan, Raster, channel, phy, pipeline, startup};
use crate::hdr;
use crate::modes::Timing;
use pectin_driver_audio::hdmi::{MODE_ACTIVE, packet};

const BLANK_PIXELS: u32 = 1 << 18;

pub trait Bus: phy::Bus {
    fn hdmi(&self) -> impl Region;
    fn dvp(&self) -> impl Region;
    fn valve(&self) -> impl Region;
    fn csc(&self) -> impl Region;
    fn video(&self) -> impl Region;
    fn hvs(&self) -> impl Region;
    fn controller(&self) -> impl Region;
    fn dsb_sy(&self);
    fn packet(&self) -> impl Region;
    fn separate_packet_bank(&self) -> bool;
    fn unconfirmed_hdr(&self, port: u32);
    fn scdc_write(&self, port: u32, offset: u8, value: u8) -> bool;
    fn report(
        &self,
        port: u32,
        timing: &Timing,
        chip: u8,
        out: &ModeSetResult,
        high: bool,
        acknowledged: bool,
    );
}

pub struct Start<'a> {
    pub plan: &'a Plan,
    pub image: &'a Raster,
    pub frame: &'a AviImage,
    pub output: &'a mut ModeSetResult,
    pub hdmi: bool,
    pub hpositive: bool,
    pub vpositive: bool,
    pub hdr_peak: u8,
    pub high: bool,
    pub acknowledged: bool,
    pub link_hz: u32,
}

#[derive(Default)]
#[repr(C)]
pub struct ModeSetResult {
    pub ok: bool,
    pub hvs_d0: bool,
    pub waits: Waits,
    pub vco_div: u32,
    pub rm_offset: u32,
    pub pclk_hz: u32,
    pub hvs_ctrl0: u32,
    pub hvs_primary: [u32; 8],
}

#[derive(Default)]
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

    pub fn record_stop(&mut self, stopped: bool) {
        self.record(Self::VALVE_STOP, stopped);
    }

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
    core.replace::<CONTROL, 1>(u32::from(hdmi))
        && poll(
            io,
            core,
            CONTROL,
            MODE_ACTIVE,
            if hdmi { MODE_ACTIVE } else { 0 },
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
    let packet = io.packet();
    if !core.replace::<CONFIG, { packet::ENABLE }>(packet::ENABLE)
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

fn stop(io: &impl Bus, port: u32, later: bool) -> bool {
    let valve = io.valve();
    let stopped = valve.replace::<4, 1>(0) && poll(io, &valve, 4, 1, 0, 5, None);

    // Always drain and blank, even after a failed request or six missed
    // polls. The caller must retire the sink before dropping the clock demand.
    let core = io.hdmi();
    let hvs = io.hvs();
    let control = channel(later, port).control0;
    io.sleep_ms(20);
    core.write(0xc4, packet::ENABLE);
    const BLANK: u32 = (1 << 23) | BLANK_PIXELS;
    io.video().replace_word(0x44 + 4 * port, BLANK, BLANK);
    io.sleep_ms(2);

    valve.replace::<0, 1>(0);
    valve.replace::<0, 2>(2);
    const ENABLED: u32 = 1 << 31;
    const RESET: u32 = 1 << 30;
    if hvs.read(control).is_some_and(|word| word & ENABLED != 0) {
        hvs.replace_word(control, RESET, RESET);
        hvs.replace_word(control, ENABLED, 0);
    }
    phy::disable(io);
    core.replace::<0x1e4, 1>(0);
    stopped
}

pub fn program(
    io: &impl Bus,
    port: u32,
    later: bool,
    sink: &mut State,
    start: Option<&mut Start<'_>>,
) -> bool {
    if port >= 2 {
        return false;
    }
    let Some(start) = start else {
        let stopped = stop(io, port, later);
        sink.run(io, port, Phase::Retire, 0);
        return stopped;
    };
    let before = start.high && sink.run(io, port, Phase::Prepare, start.link_hz);
    let core = io.hdmi();
    let valve = io.valve();
    if start.high && !core.replace::<0x1e4, 1>(1) {
        return false;
    }
    start.output.vco_div = start.plan.divider;
    start.output.rm_offset = start.plan.count;
    if !phy::program(io, start.plan)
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
    let offset = 0x44 + 4 * port;
    let Some(old) = video.read(offset) else {
        return false;
    };
    let word = startup(old, start.hpositive, start.vpositive);
    video.write(offset, word);
    video.write(offset, word & !BLANK_PIXELS);
    let waits = &mut start.output.waits;
    if !schedule(io, &core, start.hdmi, waits) {
        return false;
    }

    // Each packet occupies nine words. An unconfirmed HDR packet is logged
    // before attempting AVI and does not change the required waits.
    if start.hdr_peak != 0 {
        let mut frame = [0; 9];
        hdr::infoframe(start.hdr_peak, &mut frame);
        if !publish::<{ packet::HDR_OFFSET }, { packet::HDR_MASK }>(io, &core, &frame, None) {
            io.unconfirmed_hdr(port);
        }
    }
    if start.hdmi
        && !publish::<{ packet::AVI_OFFSET }, { packet::AVI_MASK }>(
            io,
            &core,
            start.frame,
            Some(waits),
        )
    {
        return false;
    }
    if !align_fifo(io, &core, waits) || !waits.confirmed(start.hdmi) {
        return false;
    }
    // A live retry is required even when the receiver answered before startup.
    let after = sink.run(io, port, Phase::Live, 0);
    start.acknowledged = before || after;
    true
}
