//! BCM2712 power button policy from drivers/power/pwrbtn_bcm2712.hpp.
#![forbid(unsafe_code)]

const GIO_BANK_STRIDE: u32 = 0x20;
const PWR_GPIO_BIT: u32 = 1 << 20;

pub fn gio_reg(bank: u32, reg: u32) -> u32 {
    bank.wrapping_mul(GIO_BANK_STRIDE).wrapping_add(reg)
}

#[repr(C)]
pub struct PinFields {
    pub mux_off: u32,
    pub mux_shift: u32,
    pub pull_off: u32,
    pub pull_shift: u32,
}

impl PinFields {
    pub fn fsel(&self, mux: u32) -> u32 {
        mux.wrapping_shr(self.mux_shift) & 0xf
    }

    pub fn pull(&self, pull: u32) -> u32 {
        pull.wrapping_shr(self.pull_shift) & 0x3
    }
}

// The PMIC drives PWR_GPIO low while the button is held.
pub fn level_is_pressed(data: u32) -> bool {
    data & PWR_GPIO_BIT == 0
}

pub fn line_is_input(iodir: u32) -> bool {
    iodir & PWR_GPIO_BIT != 0
}

pub fn bus_reads_valid(data: u32, iodir: u32) -> bool {
    // An unreachable GPIO block returns all ones for both registers.
    data != u32::MAX || iodir != u32::MAX
}

// AppleVirtualPlatformButtons in 26B131 reports Consumer/Power keyboard events.
const KEYBOARD: u32 = 3;
const CONSUMER: u32 = 0x0c;
const POWER: u32 = 0x30;

pub fn copy_event_matches(event_type: u32, has_matching: bool, page: u32, usage: u32) -> bool {
    event_type == KEYBOARD && (!has_matching || (page == CONSUMER && usage == POWER))
}

#[repr(C)]
pub struct HidKeyEvent {
    pub page: u32,
    pub usage: u32,
    pub down: bool,
}

pub fn power_key_event(down: bool) -> HidKeyEvent {
    HidKeyEvent {
        page: CONSUMER,
        usage: POWER,
        down,
    }
}

#[repr(u32)]
pub enum Mode {
    Off = 0,
    On = 1,
    Observe = 2,
}

pub fn parse_mode(present: bool, value: i32) -> Mode {
    match (present, value) {
        (true, 0) => Mode::Off,
        (true, 2) => Mode::Observe,
        _ => Mode::On,
    }
}

pub fn clamp_u32(present: bool, value: i32, default: u32, lo: u32, hi: u32) -> u32 {
    if !present {
        default
    } else if value < lo as i32 {
        lo
    } else if value > hi as i32 {
        hi
    } else {
        value as u32
    }
}

#[repr(u8)]
pub enum Edge {
    None = 0,
    Press = 1,
    Release = 2,
}

// Only the work loop updates this history. The HID service can query the
// reported level at any time, so the native caller supplies an atomic snapshot.
#[repr(C)]
#[derive(Default)]
pub struct Samples {
    pub debounce_us: u64,
    pub candidate_since_us: u64,
    pub have_sample: bool,
    pub candidate_pressed: bool,
    pub armed: bool,
}

impl Samples {
    pub fn reset(&mut self, debounce_us: u64) {
        *self = Self {
            debounce_us,
            ..Self::default()
        };
    }

    pub fn step(&mut self, pressed: bool, now_us: u64, reported_pressed: bool) -> Edge {
        if !self.have_sample || pressed != self.candidate_pressed {
            self.have_sample = true;
            self.candidate_pressed = pressed;
            self.candidate_since_us = now_us;
            return Edge::None;
        }
        let Some(elapsed) = now_us.checked_sub(self.candidate_since_us) else {
            return Edge::None;
        };
        if elapsed < self.debounce_us {
            return Edge::None;
        }
        // Ignore a button held at boot until the first stable release.
        if !self.armed {
            self.armed = !pressed;
            return Edge::None;
        }
        if pressed == reported_pressed {
            Edge::None
        } else if pressed {
            Edge::Press
        } else {
            Edge::Release
        }
    }
}

#[repr(C)]
pub struct PressStats {
    pub presses: u32,
    pub press_start_us: u64,
    pub last_hold_ms: u64,
}

impl PressStats {
    pub fn on_edge(&mut self, edge: Edge, edge_us: u64) {
        match edge {
            Edge::Press => {
                self.presses = self.presses.wrapping_add(1);
                self.press_start_us = edge_us;
            }
            Edge::Release if edge_us >= self.press_start_us => {
                self.last_hold_ms = (edge_us - self.press_start_us) / 1000;
            }
            _ => {}
        }
    }
}
