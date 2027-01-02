//! Bus negotiation from drivers/storage/sdhci/bus.hpp at fa7c578 and
//! CMD6/CMD19 from drivers/storage/sdhci/sdhci_bcm2712.cpp at 7891679.
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use core::ffi::CStr;

use crate::{
    command::{Host, READABLE, Register, Request},
    retry,
    transfer::internal_clock,
};

// CMD6 group 1 access codes also select the speed in Host Control 2.
const HIGH_SPEED: u8 = 1;
const SDR50: u8 = 2;
const SDR104: u8 = 3;
const DDR50: u8 = 4;

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Capabilities {
    pub access: u8,
    pub current: u8,
}

// Group 4 selects 200, 400, 600 or 800 mA.
pub fn limit(current: u8) -> u32 {
    (1..=3).rev().find(|i| current & (1 << i) != 0).unwrap_or(0)
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct Health {
    pub commands: u64,
    pub failures: u64,
}

impl Health {
    pub fn record(mut self, ok: bool) -> Self {
        self.commands = self.commands.wrapping_add(1);
        self.failures = self.failures.wrapping_add(u64::from(!ok));
        self
    }

    pub fn too_fast(self) -> bool {
        // AppleSDXC counts failures over the card's entire time in the slot.
        self.failures
            > if self.commands <= 100 {
                3
            } else {
                self.commands / 16
            }
    }
}

pub const fn slower(mhz: u32) -> u32 {
    match mhz {
        101.. => 100,
        51.. => 50,
        26.. => 25,
        _ => 0,
    }
}

pub trait Tuner {
    fn commands(&self) -> &impl Host;
    fn read_control2(&self) -> u16;
    fn write_control2(&self, value: u16);
    fn deadline(&self, us: u64) -> u64;
    fn expired(&self, end: u64) -> bool;
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct Tuning {
    pub loops: u32,
    pub tuned: bool,
}

pub trait Port {
    fn tuner(&self) -> &impl Tuner;
    fn log_capabilities(&self, caps: Capabilities);
    fn time_left(&self, stage: &'static CStr) -> bool;
    fn read_control1(&self) -> u32;
    fn write_control1(&self, value: u32);
    fn prepare_clock(&self) -> u32;
    fn start_clock(&self, target_hz: u32, control: u32) -> bool;
    fn blocks(&self) -> u64;
    fn reader(&self, blocks: u32) -> impl retry::Port + '_;
    type Snapshot;
    fn snapshot(&self, bytes: u32) -> Self::Snapshot;
    fn matches(&self, saved: Self::Snapshot, bytes: u32) -> bool;
    fn log_tuning(&self, mode: u8, limit: u32, result: Tuning, verified: bool);
}

// CMD6 and CMD19 both request a single 64-byte block with an R1 response.
fn read_block(index: u32, parameter: u32) -> Request {
    Request {
        index,
        parameter,
        flags: 0x3a,
    }
}

struct SwitchStatus {
    caps: Capabilities,
    selected: u8,
}

impl SwitchStatus {
    fn decode(bytes: &[u8; 64]) -> Self {
        Self {
            caps: Capabilities {
                access: bytes[13],
                current: bytes[7],
            },
            selected: bytes[16] & 15,
        }
    }
}

fn switch(card: &impl Port, parameter: u32) -> Option<SwitchStatus> {
    let mut status = [0; 64];
    read_block(6, parameter)
        .execute(card.tuner().commands(), None, &mut status)
        .then(|| SwitchStatus::decode(&status))
}

fn capabilities(card: &impl Port) -> Capabilities {
    if let Some(status) = switch(card, 0x00ff_ffff) {
        card.log_capabilities(status.caps);
        status.caps
    } else {
        Capabilities {
            access: 3,
            current: 1,
        }
    }
}

fn select(card: &impl Port, mode: u8, limit: u32) -> bool {
    let parameter = 0x80ff_0ff0 | ((limit & 15) << 12) | u32::from(mode & 15);
    switch(card, parameter).is_some_and(|status| status.selected == mode & 15)
}

pub fn tune(port: &impl Tuner) -> Tuning {
    const EXECUTE: u16 = 0x40;
    const TUNED: u16 = 0x80;
    let host = port.commands();
    if !host.available(3) {
        return Tuning::default();
    }
    port.write_control2(port.read_control2() | EXECUTE);
    let end = port.deadline(150_000);
    // Report the loop counter verbatim, including 41 on exhaustion.
    let mut loops = 1;
    let mut tuned = false;
    while loops <= 40 && !port.expired(end) {
        // CMD19 polls Buffer Read Ready itself. The controller consumes
        // the tuning block without a host payload read.
        read_block(19, 0).start(64, |register, value| host.write(register, value));
        let status = host.poll(READABLE, 10_000, 0);
        if status != 0 {
            host.write(Register::Interrupt, status);
        }
        let control = port.read_control2();
        if control & EXECUTE == 0 {
            tuned = control & TUNED != 0;
            break;
        }
        loops += 1;
    }
    host.write(Register::Interrupt, u32::MAX);
    host.recover();
    Tuning { loops, tuned }
}

// Verify the new bus timing with two CRC-checked reads of the same prefix,
// regardless of the disk format. The native bounce buffer also owns the
// snapshot. A recovery during either transfer can reenter negotiation.
fn verify(card: &impl Port) -> bool {
    let blocks = if card.blocks() >= 4 { 4 } else { 1 };
    let bytes = blocks * 512;
    if !retry::run(&card.reader(blocks), blocks) {
        return false;
    }
    let saved = card.snapshot(bytes);
    retry::run(&card.reader(blocks), blocks) && card.matches(saved, bytes)
}

fn tune_and_verify(card: &impl Port, mode: u8, limit: u32) -> bool {
    let result = tune(card.tuner());
    let ready = result.tuned && verify(card);
    card.log_tuning(mode, limit, result, ready);
    ready
}

const fn host_control(old: u16, mode: u8) -> u16 {
    // Keep the tuned clock on the first SDR104 attempt.
    let clear = if mode == SDR104 { 7 } else { 0x87 };
    (old & !clear) | mode as u16
}

fn control(card: &impl Port, mode: u8) {
    let tuner = card.tuner();
    let old = tuner.read_control2();
    tuner.write_control2(host_control(old, mode));
}

fn high_speed(card: &impl Port) {
    card.write_control1(card.read_control1() | 4);
}

pub fn clock(card: &impl Port, hz: u32) -> bool {
    // Read the source after gating the clock and selecting BCM2712 pin timing.
    let source = card.prepare_clock();
    card.start_clock(hz, internal_clock(source, hz))
}

pub fn negotiate(
    card: &impl Port,
    low_voltage: bool,
    requested: i32,
    speed_limit: u32,
) -> (Option<&'static CStr>, u32) {
    // Step-down caps the boot argument before applying the usual default.
    let requested = if speed_limit != 0 && (requested <= 0 || requested as u32 > speed_limit) {
        speed_limit as i32
    } else {
        requested
    };
    let max = match requested {
        1..=200 => requested as u32,
        _ => 200,
    };
    if low_voltage && max >= 50 {
        let caps = capabilities(card);
        let current = limit(caps.current);
        for (mode, mhz, stage, name) in [
            (SDR104, 200, None, c"UHS-SDR104"),
            (SDR50, 100, Some(c"SDR50"), c"UHS-SDR50"),
            (DDR50, 50, Some(c"DDR50"), c"UHS-DDR50"),
        ] {
            // A budget check precedes even a mode that would be skipped.
            if stage.is_some_and(|stage| !card.time_left(stage)) {
                return (None, 0);
            }
            if mhz > max || caps.access & (1 << mode) == 0 || !select(card, mode, current) {
                continue;
            }
            control(card, mode);
            high_speed(card);
            if !clock(card, mhz * 1_000_000) {
                continue;
            }
            if mode == DDR50 {
                if !verify(card) {
                    continue;
                }
            } else if !tune_and_verify(card, mode, current) {
                clock(card, 25_000_000);
                continue;
            }
            return (Some(name), mhz);
        }
    }

    let mut name = c"DS-25";
    let mut mhz = max.min(50);
    if mhz > 25 {
        if select(card, HIGH_SPEED, 0) {
            high_speed(card);
            if low_voltage {
                control(card, HIGH_SPEED);
            }
            name = if low_voltage { c"UHS-SDR25" } else { c"HS-50" };
        } else {
            mhz = 25;
        }
    }
    (
        Some(name),
        if clock(card, mhz * 1_000_000) { mhz } else { 0 },
    )
}
