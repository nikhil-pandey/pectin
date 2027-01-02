//! Cooling policy from drivers/sensors/fan_control.hpp and fan_rp1.cpp. The RP1
//! driver owns the hardware and serializes updates. Temperatures are in millidegrees Celsius.
#![forbid(unsafe_code)]

use crate::cooling::{CONNECTOR, DISABLED, OTHER};
use core::ffi::CStr;
use core::mem::{align_of, offset_of, size_of};
use pectin_kernel_io_pages::IoPages;

#[cfg(test)]
mod tests;

// Shared with platform/bcm2712/cooling.hpp and drivers/sensors/fan_rp1.hpp.
#[repr(C)]
#[cfg_attr(test, derive(Debug, Default, PartialEq, Eq))]
pub(crate) struct Step {
    pub(crate) enter: u32,
    pub(crate) hysteresis: u32,
    pub(crate) level: u32,
}

#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub(crate) struct Config {
    pub(crate) route: u8,
    pub(crate) tach: bool,
    pub(crate) valid: bool,
    pub(crate) steps: [Step; 4],
    pub(crate) period_ns: u32,
    pub(crate) poll_ms: u32,
    pub(crate) critical: u32,
}

#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub(crate) struct Telemetry {
    temp_millic: u32,
    duty: u32,
    pub(crate) tach_rpm: u32,
    pub(crate) requested_rpm: u32,
    pub(crate) active: bool,
    pub(crate) automatic: bool,
    pub(crate) measured: bool,
    pub(crate) controllable: bool,
    pub(crate) manual: bool,
}

#[repr(i32)]
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(crate) enum RequestResult {
    Success,
    Busy,
    Invalid,
    Unavailable,
    Denied,
}

#[repr(u32)]
#[cfg_attr(test, derive(Debug, PartialEq, Eq, Default))]
pub(crate) enum Condition {
    #[cfg_attr(test, default)]
    Unobserved,
    Stopped,
    Starting,
    Running,
    MissingFeedback,
    Emergency,
}

// PWM levels are 0..255. Round up in ns, then to the nearest 20 ns RP1 tick.
pub(crate) fn pwm_ticks(period_ns: u32, level: u32) -> u32 {
    let ns = level
        .wrapping_mul(period_ns.wrapping_sub(1))
        .wrapping_add(254)
        / 255;
    (ns + 10) / 20
}

#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub(crate) struct Trips {
    raised: [bool; 4],
}

impl Trips {
    pub(crate) fn update(&mut self, config: &Config, temp: u32) -> u32 {
        let mut level = 0;
        for (raised, step) in self.raised.iter_mut().zip(&config.steps) {
            let threshold = if *raised {
                step.enter.wrapping_sub(step.hysteresis)
            } else {
                step.enter
            };
            *raised = temp >= threshold;
            if *raised {
                level = step.level;
            }
        }
        level
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Default))]
struct Point {
    duty: u32,
    rpm: u32,
}

#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub(crate) struct Range {
    low: Point,
    high: Point,
}

impl Range {
    fn observe(&mut self, point: Point) {
        if self.low.duty == 0 || point.duty < self.low.duty {
            self.low = point;
        }
        if point.duty > self.high.duty {
            self.high = point;
        }
    }

    pub(crate) fn ready(&self) -> bool {
        self.low.duty < self.high.duty && self.low.rpm < self.high.rpm
    }
}

#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub(crate) struct Controller {
    state: Telemetry,
    policy: Trips,
    range: Range,
    condition: Condition,
    // An opaque identity for comparison only. Zero means no client owns the fan.
    owner: usize,
    floor: u32,
    boost: u32,
    lower: u32,
    upper: u32,
    missed: u32,
    zero_ticks: u32,
    stable: u32,
    previous: u32,
    hot: bool,
    seen: bool,
}

#[repr(C)]
pub(crate) struct Board {
    base: u64,
    page_mask: u64,
    has_lock: bool,
}

#[repr(C)]
pub(crate) struct Program {
    period_ms: u32,
    pwm: bool,
    tach: bool,
}

pub(crate) enum Property {
    Flag(bool),
    Text(&'static CStr),
    Number(u32, u32),
}

impl Controller {
    // Establish full cooling before touching the shared clock. A failed
    // electrical check must switch the pin back from PWM to GPIO.
    pub(crate) fn start(
        &mut self,
        config: &Config,
        mode: u32,
        open: impl FnOnce(&'static CStr, bool) -> Board,
        connect: impl FnOnce(&IoPages, &IoPages, &IoPages, u32, u32) -> bool,
        full: impl Fn(),
        probe: impl FnOnce(&IoPages, &IoPages, u32, u32, u32) -> u32,
    ) -> Program {
        let route = match config.route {
            _ if mode == 0 => c"external",
            CONNECTOR => c"rp1-pwm1-gpio45",
            DISABLED => c"disabled",
            OTHER => c"unmanaged",
            _ => c"unknown",
        };
        let board = open(route, config.valid);
        // RP1 bank 2 contains GPIO45. Map the larger RIO window for
        // its atomic aliases. Native code stops on the first failed map.
        const BANK: u32 = 0x100;
        const RIO: u32 = 0x4000;
        let pages = |offset, bytes: u32| {
            IoPages::covering(
                board.base.wrapping_add(offset),
                bytes as usize,
                board.page_mask,
            )
        };
        let mut pwm = false;
        if board.base != 0
            && config.route == CONNECTOR
            && (1..=3).contains(&mode)
            && connect(
                &pages(0xd8000, BANK),
                &pages(0xe8000, RIO),
                &pages(0xf8000, BANK),
                BANK,
                RIO,
            )
        {
            full();
            self.state.active = true;
            if board.has_lock && mode != 1 && config.valid {
                let range = config.period_ns.wrapping_add(10) / 20;
                let high = probe(
                    &pages(0x9c000, BANK),
                    &pages(0x18000, BANK),
                    BANK,
                    range,
                    pwm_ticks(config.period_ns, 128),
                );
                pwm = (150..=850).contains(&high);
            }
            self.state.automatic = pwm;
            if !pwm {
                full();
                self.emergency(Condition::Emergency);
            }
        }
        Program {
            period_ms: if config.valid { config.poll_ms } else { 1000 },
            pwm,
            tach: pwm && config.tach,
        }
    }

    pub(crate) fn worker_failed(&mut self, program: &mut Program) {
        program.pwm = false;
        program.tach = false;
        self.state.automatic = false;
        self.emergency(Condition::Emergency);
    }

    pub(crate) fn publish(&self, mut set: impl FnMut(&'static CStr, Property)) {
        use Property::{Flag, Number, Text};
        let s = &self.state;
        set(c"Pi5SoCTemperatureValid", Flag(s.temp_millic != 0));
        if s.temp_millic != 0 {
            set(c"Pi5SoCTemperatureMilliC", Number(s.temp_millic, 64));
            set(
                c"Pi5SoCTemperatureC",
                Number(s.temp_millic.wrapping_add(500) / 1000, 64),
            );
        }
        if !s.active {
            return;
        }
        let condition = match self.condition {
            Condition::Unobserved => c"unobserved",
            Condition::Stopped => c"stopped",
            Condition::Starting => c"starting",
            Condition::Running => c"running",
            Condition::MissingFeedback => c"feedback lost",
            Condition::Emergency => c"emergency",
        };
        let mode = if !s.automatic {
            c"full"
        } else if s.manual {
            c"manual"
        } else {
            c"automatic"
        };
        set(c"Pi5FanState", Text(condition));
        set(c"Pi5FanMode", Text(mode));
        let percent = s.duty.wrapping_mul(100).wrapping_add(127) / 255;
        set(c"Pi5FanDutyPercent", Number(percent, 32));
        set(c"Pi5FanLevel", Number(s.duty, 32));
        set(c"Pi5FanTachValid", Flag(s.measured));
        if s.measured {
            set(c"Pi5FanTach", Number(s.tach_rpm, 32));
        }
        set(c"Pi5FanControlAvailable", Flag(s.controllable));
        set(c"Pi5FanRequestedRPM", Number(s.requested_rpm, 32));
        if self.range.ready() {
            set(c"Pi5FanObservedLowRPM", Number(self.range.low.rpm, 32));
            set(c"Pi5FanObservedHighRPM", Number(self.range.high.rpm, 32));
        }
    }

    pub(crate) fn release(&mut self, client: usize) {
        if self.owner == client {
            self.owner = 0;
            self.state.manual = false;
            self.state.requested_rpm = 0;
            self.boost = 0;
        }
    }

    pub(crate) fn request(
        &mut self,
        client: usize,
        mode: bool,
        value: u32,
        privileged: bool,
    ) -> RequestResult {
        use RequestResult::*;
        if client == 0 || !privileged {
            return Denied;
        }
        if self.owner != 0 && self.owner != client {
            return Busy;
        }
        if mode && value == 0 {
            self.release(client);
            return Success;
        }
        if !self.state.controllable {
            return Unavailable;
        }
        if mode {
            if value != 1 {
                return Invalid;
            }
            self.owner = client;
            self.state.manual = true;
            return Success;
        }
        if client != self.owner {
            return Denied;
        }
        if value < self.range.low.rpm || value > self.range.high.rpm {
            return Invalid;
        }
        if self.state.requested_rpm != value {
            self.state.requested_rpm = value;
            self.lower = self.range.low.duty;
            self.upper = self.range.high.duty;
            self.boost = if value == self.range.high.rpm {
                self.upper
            } else if value == self.range.low.rpm {
                self.lower
            } else {
                self.lower.wrapping_add(self.upper) / 2
            };
        }
        Success
    }

    pub(crate) fn emergency(&mut self, reason: Condition) {
        self.release(self.owner);
        self.state.controllable = false;
        self.condition = reason;
        self.state.duty = 255;
        self.stable = 0;
    }

    // Tach feedback describes the previous commanded duty. With no prior
    // positive reading a zero alone cannot establish a stall.
    pub(crate) fn sample(&mut self, config: &Config, temp: u32, rpm: u32, throttled: bool) {
        let old = self.state.duty;
        self.state.temp_millic = if temp < 125_000 { temp } else { 0 };
        self.state.measured = config.tach && rpm != u32::MAX;
        self.state.tach_rpm = if self.state.measured { rpm } else { 0 };
        self.seen |= self.state.tach_rpm != 0;
        if self.state.temp_millic == 0 {
            let first = self.missed == 0;
            self.missed = self.missed.wrapping_add(1);
            if first && old != 0 {
                return;
            }
            return self.emergency(Condition::Emergency);
        }
        self.missed = 0;
        self.hot = throttled;
        if !config.valid || self.hot || temp >= config.critical {
            return self.emergency(Condition::Emergency);
        }
        self.floor = self.policy.update(config, temp);
        if old == 0 || self.state.tach_rpm != 0 {
            self.zero_ticks = 0;
        } else if config.tach && self.seen {
            self.zero_ticks = self.zero_ticks.wrapping_add(1);
            if self.zero_ticks >= 3 {
                return self.emergency(Condition::MissingFeedback);
            }
        }

        self.condition = if !self.state.measured || !self.seen {
            Condition::Unobserved
        } else if self.state.tach_rpm != 0 {
            Condition::Running
        } else if old != 0 {
            Condition::Starting
        } else {
            Condition::Stopped
        };

        // Learn bounds only at a sustained automatic level with two nonzero
        // readings within 5%. The bounds describe this boot, not rated limits.
        let stable_rpm = self.stable >= 2 && self.state.tach_rpm != 0;
        if stable_rpm
            && !self.state.manual
            && old != 0
            && old == self.floor
            && self.previous != 0
            && rpm.abs_diff(self.previous) <= self.previous / 20
        {
            self.range.observe(Point { duty: old, rpm });
        }
        self.state.controllable =
            self.state.measured && self.range.ready() && (old == 0 || self.state.tach_rpm != 0);
        if !self.state.measured {
            self.release(self.owner);
        }
        if stable_rpm && self.state.requested_rpm != 0 {
            self.adjust_boost(old, rpm);
        }
        self.state.duty = self.boost.max(self.floor);
        if old != self.state.duty {
            self.stable = 0;
        } else if self.stable < 3 {
            self.stable += 1;
        }
        self.previous = self.state.tach_rpm;
    }

    // Bisect the observed range, then trim one duty unit if the load changes.
    fn adjust_boost(&mut self, old: u32, rpm: u32) {
        let target = self.state.requested_rpm;
        let band = target / 50;
        if rpm < target - band && old < self.range.high.duty {
            self.lower = old;
            self.boost = if self.upper > old {
                old.wrapping_add(self.upper).wrapping_add(1) / 2
            } else {
                old + 1
            };
        } else if rpm > target
            && rpm - target > band
            && old == self.boost
            && old > self.range.low.duty
        {
            self.upper = old;
            self.boost = if self.lower < old {
                old.wrapping_add(self.lower) / 2
            } else {
                old - 1
            };
        }
    }
}

pub(crate) fn filter(filtered: &mut u32, raw: u32, critical: u32) -> u32 {
    if raw == 0 || raw >= 125_000 {
        return raw;
    }
    // High temperatures bypass the 1/4-weight moving average immediately.
    *filtered = if *filtered == 0 || raw >= critical.min(75_000) {
        raw
    } else {
        filtered.wrapping_mul(3).wrapping_add(raw).wrapping_add(2) / 4
    };
    *filtered
}

pub(crate) fn slew(current: u32, target: u32, snap: bool) -> u32 {
    if snap || target >= 255 || target == current {
        return target;
    }
    if target > current {
        return if current == 0 {
            target.min(75)
        } else {
            target.min(current + 10)
        };
    }
    let next = current - (current - target).min(8);
    if target == 0 && next < 40 { 0 } else { next }
}

#[repr(C)]
pub(crate) struct PollSample {
    temp: u32,
    rpm: u32,
    temp_ok: bool,
    pwm_ok: bool,
    initial: bool,
}

#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub(crate) struct PollState {
    filtered: u32,
    current: u32,
    applied_duty: u32,
    odd_tick: bool,
}

#[repr(C)]
pub(crate) struct Drive {
    ticks: u32,
    write: bool,
    stats: bool,
}

impl PollState {
    // The native worker writes the PWM duty while still locked. It samples
    // V3D statistics after publication on every second non-initial poll.
    pub(crate) fn update(
        &mut self,
        control: &mut Controller,
        config: &Config,
        sample: PollSample,
    ) -> Drive {
        let initial = sample.initial;
        let write = self.adjust(control, config, sample);
        if !initial {
            self.odd_tick = !self.odd_tick;
        }
        Drive {
            ticks: if write {
                pwm_ticks(config.period_ns, self.applied_duty)
            } else {
                0
            },
            write,
            stats: !initial && !self.odd_tick,
        }
    }

    fn adjust(&mut self, control: &mut Controller, config: &Config, sample: PollSample) -> bool {
        let temp = if sample.temp_ok && sample.temp < 125_000 {
            sample.temp
        } else {
            0
        };
        if !sample.pwm_ok {
            control.state.temp_millic = temp;
            return false;
        }
        let critical = if config.valid {
            config.critical
        } else {
            85_000
        };
        let filtered = filter(&mut self.filtered, temp, critical);
        let hot = pectin_platform_firmware::clock_throttled(control.hot, filtered);
        control.sample(config, filtered, sample.rpm, hot);
        let snap = sample.initial
            || control.state.manual
            || matches!(
                control.condition,
                Condition::Emergency | Condition::MissingFeedback
            );
        self.current = slew(self.current, control.state.duty, snap);
        if sample.initial || self.current != self.applied_duty {
            self.applied_duty = self.current;
            return true;
        }
        false
    }
}

// Mirror the native header's layout checks on every host and kernel build.
const _: () = {
    assert!(size_of::<Step>() == 12 && size_of::<Config>() == 64);
    assert!(offset_of!(Config, steps) == 4 && offset_of!(Config, critical) == 60);
    assert!(size_of::<Telemetry>() == 24 && offset_of!(Telemetry, manual) == 20);
    assert!(size_of::<Trips>() == 4 && size_of::<Range>() == 16);
    assert!(size_of::<Controller>() == 96 && align_of::<Controller>() == 8);
    assert!(offset_of!(Controller, policy) == 24 && offset_of!(Controller, range) == 28);
    assert!(offset_of!(Controller, condition) == 44 && offset_of!(Controller, owner) == 48);
    assert!(offset_of!(Controller, floor) == 56 && offset_of!(Controller, hot) == 88);
    assert!(size_of::<PollSample>() == 12 && align_of::<PollSample>() == 4);
    assert!(offset_of!(PollSample, temp) == 0 && offset_of!(PollSample, rpm) == 4);
    assert!(offset_of!(PollSample, temp_ok) == 8 && offset_of!(PollSample, pwm_ok) == 9);
    assert!(offset_of!(PollSample, initial) == 10);
    assert!(size_of::<PollState>() == 16 && align_of::<PollState>() == 4);
    assert!(offset_of!(PollState, filtered) == 0 && offset_of!(PollState, current) == 4);
    assert!(offset_of!(PollState, applied_duty) == 8 && offset_of!(PollState, odd_tick) == 12);
    assert!(size_of::<Board>() == 24 && align_of::<Board>() == 8);
    assert!(offset_of!(Board, base) == 0 && offset_of!(Board, page_mask) == 8);
    assert!(offset_of!(Board, has_lock) == 16);
    assert!(size_of::<Program>() == 8 && align_of::<Program>() == 4);
    assert!(offset_of!(Program, period_ms) == 0 && offset_of!(Program, pwm) == 4);
    assert!(offset_of!(Program, tach) == 5);
    assert!(size_of::<Drive>() == 8 && align_of::<Drive>() == 4);
    assert!(offset_of!(Drive, ticks) == 0 && offset_of!(Drive, write) == 4);
    assert!(offset_of!(Drive, stats) == 5);
};
