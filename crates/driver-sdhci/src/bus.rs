//! Bus negotiation from drivers/storage/sdhci/bus.hpp at fa7c578.
#![forbid(unsafe_code)]

use core::ffi::CStr;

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

pub fn host_control(old: u16, mode: u8) -> u16 {
    // Keep the tuned clock on the first SDR104 attempt.
    let clear = if mode == SDR104 { 7 } else { 0x87 };
    (old & !clear) | u16::from(mode)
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
    fn control(&self, mode: u8);
    fn high_speed(&self);
    fn clock(&self, mhz: u32) -> bool;
    fn verify(&self) -> bool;
    fn tune_and_verify(&self, mode: u8, limit: u32) -> bool;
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
            card.control(mode);
            card.high_speed();
            if !card.clock(mhz) {
                continue;
            }
            if mode == DDR50 {
                if !card.verify() {
                    continue;
                }
            } else if !card.tune_and_verify(mode, current) {
                card.clock(25);
                continue;
            }
            return (Some(name), mhz);
        }
    }

    let mut name = c"DS-25";
    let mut mhz = max.min(50);
    if mhz > 25 {
        if card.select(HIGH_SPEED, 0) {
            card.high_speed();
            if low_voltage {
                card.control(HIGH_SPEED);
            }
            name = if low_voltage { c"UHS-SDR25" } else { c"HS-50" };
        } else {
            mhz = 25;
        }
    }
    (Some(name), if card.clock(mhz) { mhz } else { 0 })
}
