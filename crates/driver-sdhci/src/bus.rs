//! Bus negotiation from drivers/storage/sdhci/bus.hpp at fa7c578.
#![forbid(unsafe_code)]

use core::ffi::CStr;

use crate::transfer::internal_clock;

// CMD6 group 1 access codes also select the speed in Host Control 2.
const HIGH_SPEED: u8 = 1;
const SDR50: u8 = 2;
const SDR104: u8 = 3;
const DDR50: u8 = 4;

#[repr(C)]
pub struct Capabilities {
    pub access: u8,
    pub current: u8,
}

// Group 4 selects 200, 400, 600 or 800 mA.
pub fn limit(current: u8) -> u32 {
    (1..=3).rev().find(|i| current & (1 << i) != 0).unwrap_or(0)
}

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

pub fn slower(mhz: u32) -> u32 {
    match mhz {
        101.. => 100,
        51.. => 50,
        26.. => 25,
        _ => 0,
    }
}

pub trait Port {
    fn capabilities(&self) -> Capabilities;
    fn time_left(&self, stage: &'static CStr) -> bool;
    fn select(&self, mode: u8, limit: u32) -> bool;
    fn read_control2(&self) -> u16;
    fn write_control2(&self, value: u16);
    fn read_control1(&self) -> u32;
    fn write_control1(&self, value: u32);
    fn prepare_clock(&self) -> u32;
    fn start_clock(&self, target_hz: u32, control: u32) -> bool;
    fn verify(&self) -> bool;
    fn tune_and_verify(&self, mode: u8, limit: u32) -> bool;
}

fn control(card: &impl Port, mode: u8) {
    // Keep the tuned clock on the first SDR104 attempt.
    let clear = if mode == SDR104 { 7 } else { 0x87 };
    let old = card.read_control2();
    card.write_control2((old & !clear) | u16::from(mode));
}

fn high_speed(card: &impl Port) {
    card.write_control1(card.read_control1() | 4);
}

fn clock(card: &impl Port, mhz: u32) -> bool {
    // Negotiation requests 1..=200 MHz. Read the source frequency after
    // the native controller gates the clock and selects BCM2712 pin timing.
    let hz = mhz * 1_000_000;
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
        let caps = card.capabilities();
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
            if mhz > max || caps.access & (1 << mode) == 0 || !card.select(mode, current) {
                continue;
            }
            control(card, mode);
            high_speed(card);
            if !clock(card, mhz) {
                continue;
            }
            if mode == DDR50 {
                if !card.verify() {
                    continue;
                }
            } else if !card.tune_and_verify(mode, current) {
                clock(card, 25);
                continue;
            }
            return (Some(name), mhz);
        }
    }

    let mut name = c"DS-25";
    let mut mhz = max.min(50);
    if mhz > 25 {
        if card.select(HIGH_SPEED, 0) {
            high_speed(card);
            if low_voltage {
                control(card, HIGH_SPEED);
            }
            name = if low_voltage { c"UHS-SDR25" } else { c"HS-50" };
        } else {
            mhz = 25;
        }
    }
    (Some(name), if clock(card, mhz) { mhz } else { 0 })
}
