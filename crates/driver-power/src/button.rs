//! BCM2712 power button policy from drivers/power/pwrbtn_bcm2712.hpp at 390e8d6c.
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

pub(crate) const PWR_GPIO_BIT: u32 = 1 << 20;

#[repr(C)]
pub struct PinFields {
    pub mux_off: u32,
    pub mux_shift: u32,
    pub pull_off: u32,
    pub pull_shift: u32,
}

#[repr(C)]
pub struct Pin {
    pub fsel: u32,
    pub pull: u32,
}

impl PinFields {
    pub fn decode(&self, mux: u32, pull: u32) -> Pin {
        Pin {
            fsel: mux.wrapping_shr(self.mux_shift) & 0xf,
            pull: pull.wrapping_shr(self.pull_shift) & 0x3,
        }
    }
}

// The PMIC drives PWR_GPIO low while the button is held.
fn level_is_pressed(data: u32) -> bool {
    data & PWR_GPIO_BIT == 0
}

#[repr(C)]
pub struct Line {
    pub reachable: bool,
    pub input: bool,
    pub pressed: bool,
}

pub fn line(data: u32, iodir: u32) -> Line {
    Line {
        // An unreachable GPIO block returns all ones for both registers.
        reachable: data != u32::MAX || iodir != u32::MAX,
        input: iodir & PWR_GPIO_BIT != 0,
        pressed: level_is_pressed(data),
    }
}

// AppleVirtualPlatformButtons in 26B131 reports Consumer/Power keyboard events.
const KEYBOARD: u32 = 3;
pub(crate) const CONSUMER: u32 = 0x0c;
pub(crate) const POWER: u32 = 0x30;

#[repr(C)]
pub struct HidKeyEvent {
    pub page: u32,
    pub usage: u32,
    pub down: bool,
    pub send: bool,
}

pub fn copy_event(
    event_type: u32,
    has_matching: bool,
    page: u32,
    usage: u32,
    down: bool,
) -> HidKeyEvent {
    let matches = event_type == KEYBOARD && (!has_matching || (page == CONSUMER && usage == POWER));
    power_key_event(down, matches)
}

fn power_key_event(down: bool, send: bool) -> HidKeyEvent {
    HidKeyEvent {
        page: CONSUMER,
        usage: POWER,
        down,
        send,
    }
}

#[repr(u32)]
#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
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

fn clamp_u32(present: bool, value: i32, default: u32, lo: u32, hi: u32) -> u32 {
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
#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub enum Edge {
    None = 0,
    Press = 1,
    Release = 2,
}

#[repr(C)]
pub struct Timing {
    pub debounce_ms: u32,
    pub poll_ms: u32,
}

#[repr(C)]
pub struct Poll {
    pub edge_us: u64,
    pub key: HidKeyEvent,
    pub edge: Edge,
    pub just_armed: bool,
    pub pending: bool,
}

// Only the work loop updates this history. The HID service can query the
// reported level at any time, so the timer callback supplies an atomic snapshot.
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
    pub fn configure(
        &mut self,
        has_debounce: bool,
        debounce: i32,
        has_poll: bool,
        poll: i32,
    ) -> Timing {
        let debounce_ms = clamp_u32(has_debounce, debounce, 50, 10, 200);
        *self = Self {
            debounce_us: u64::from(debounce_ms) * 1_000,
            ..Self::default()
        };
        Timing {
            debounce_ms,
            poll_ms: clamp_u32(has_poll, poll, 20, 5, 25),
        }
    }

    pub fn poll(
        &mut self,
        stats: &mut PressStats,
        data: u32,
        now_us: u64,
        reported: bool,
        mode: Mode,
    ) -> Poll {
        let armed = self.armed;
        let edge = self.step(level_is_pressed(data), now_us, reported);
        let edge_us = self.candidate_since_us;
        stats.on_edge(edge, edge_us);
        let down = match edge {
            Edge::None => reported,
            Edge::Press => true,
            Edge::Release => false,
        };
        Poll {
            edge_us,
            key: power_key_event(
                down,
                matches!(mode, Mode::On) && !matches!(edge, Edge::None),
            ),
            edge,
            just_armed: !armed && self.armed,
            pending: !self.armed || self.candidate_pressed != down,
        }
    }

    fn step(&mut self, pressed: bool, now_us: u64, reported_pressed: bool) -> Edge {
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
#[derive(Default)]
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
