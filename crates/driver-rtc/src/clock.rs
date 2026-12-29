//! Calendar conversion, write coalescing and PMIC register sequencing.
#![forbid(unsafe_code)]

use crate::battery::BatteryTelemetry;
use crate::mailbox::{
    ALARM, ALARM_ENABLE, BATTERY, CHARGE, CHARGE_MAX, CHARGE_MIN, TIME, Transport,
};

// Reject an uninitialised clock before 2024 and the all-ones bus fault.
pub const MIN_EPOCH: u32 = 1_704_067_200;
const MAX_EPOCH: u32 = u32::MAX - 1;
const USEC_PER_SEC: u64 = 1_000_000;
pub const DEBOUNCE_US: u64 = 5_000_000;

pub fn epoch(seconds: u64, ns: u32) -> Option<u32> {
    let round_up = (500_000_000..1_000_000_000).contains(&ns);
    let rounded = seconds.checked_add(u64::from(round_up))?;
    let value = u32::try_from(rounded).ok()?;
    (MIN_EPOCH..=MAX_EPOCH).contains(&value).then_some(value)
}

// timed stores the difference between calendar and monotonic microseconds.
pub fn from_calendar(seconds: u64, ns: u32, monotonic: u64) -> i64 {
    seconds
        .wrapping_mul(USEC_PER_SEC)
        .wrapping_add(u64::from(ns / 1000))
        .wrapping_sub(monotonic) as i64
}

pub fn to_calendar(offset: i64, monotonic: u64) -> Option<(u64, u32)> {
    let us = u64::try_from(offset.checked_add(monotonic as i64)?).ok()?;
    Some((us / USEC_PER_SEC, (us % USEC_PER_SEC) as u32 * 1000))
}

#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub struct WriteLimiter {
    pub has_written: bool,
    pub last_epoch: u32,
    pub last_write_us: u64,
}

#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub enum WriteDecision {
    Write,
    RejectInvalid,
    Debounced,
}

impl WriteLimiter {
    pub(crate) fn record_write(&mut self, epoch: u32, now: u64) {
        *self = Self {
            has_written: true,
            last_epoch: epoch,
            last_write_us: now,
        };
    }

    // Debounced writes still report the rounded epoch. Zero is outside the valid epoch range.
    pub fn evaluate_utc(&self, seconds: u64, ns: u32, now: u64) -> (WriteDecision, u32) {
        let Some(target) = epoch(seconds, ns) else {
            return (WriteDecision::RejectInvalid, 0);
        };
        (self.evaluate(target, now), target)
    }

    fn evaluate(&self, target: u32, now: u64) -> WriteDecision {
        let elapsed = now.saturating_sub(self.last_write_us);
        if !self.has_written || elapsed >= DEBOUNCE_US {
            return WriteDecision::Write;
        }
        let predicted = u64::from(self.last_epoch) + (elapsed + 500_000) / USEC_PER_SEC;
        if predicted.abs_diff(u64::from(target)) >= 2 {
            WriteDecision::Write
        } else {
            WriteDecision::Debounced
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Default))]
pub struct Sample {
    pub raw: u32,
    pub readable: bool,
    pub valid: bool,
}

#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub struct Snapshot {
    pub time: Sample,
    pub battery: BatteryTelemetry,
    pub alarm_known: bool,
    pub alarm: u32,
}

#[repr(u8)]
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub enum Change {
    Invalid = 0,
    Deferred = 1,
    Stored = 2,
    Failed = 3,
}

// The unused alarm stores a wrapping distance from 2024, including
// starts before 2024. Leave the range of real alarm dates to other OSes.
fn is_alarm_time(value: u32) -> bool {
    (MIN_EPOCH..MIN_EPOCH.wrapping_neg()).contains(&value)
}

pub trait Clock: Transport {
    fn read(&mut self, reg: u32) -> Option<u32> {
        let mut value = 0;
        self.get(reg, &mut value).then_some(value)
    }

    fn alarm_free(&mut self) -> bool {
        self.read(ALARM_ENABLE)
            .is_some_and(|enabled| enabled & 1 == 0)
    }

    fn sample(&mut self) -> Sample {
        let mut raw = 0;
        let readable = self.get(TIME, &mut raw);
        Sample {
            raw,
            readable,
            valid: readable && epoch(raw.into(), 0).is_some(),
        }
    }

    fn inspect(&mut self, state: &mut Snapshot) {
        state.time = self.sample();
        if state.time.readable {
            let b = &mut state.battery;
            b.bbat_ok = self.get(BATTERY, &mut b.bbat_uv);
            b.chg_ok = self.get(CHARGE, &mut b.chg_uv);
            let low = self.get(CHARGE_MIN, &mut b.chg_min_uv);
            let high = self.get(CHARGE_MAX, &mut b.chg_max_uv);
            b.chg_range_ok = low && high;
            state.alarm_known = self.get(ALARM_ENABLE, &mut state.alarm);
        }
    }

    fn charge(&mut self, microvolts: u32) -> bool {
        self.read(CHARGE) == Some(microvolts) || self.set(CHARGE, microvolts)
    }

    fn start(&mut self, time: Sample) -> u32 {
        if !time.valid || !self.alarm_free() {
            return MIN_EPOCH;
        }
        self.read(ALARM)
            .filter(|&saved| !is_alarm_time(saved))
            .map(|saved| MIN_EPOCH.wrapping_add(saved))
            .filter(|&start| start <= time.raw)
            .unwrap_or(MIN_EPOCH)
    }

    fn save_start(&mut self, offset: i64) -> bool {
        let Some(rounded) = offset.checked_add(500_000) else {
            return false;
        };
        let start = rounded / USEC_PER_SEC as i64;
        if !(1..=i64::from(MAX_EPOCH)).contains(&start) || !self.alarm_free() {
            return false;
        }
        let distance = (start as u32).wrapping_sub(MIN_EPOCH);
        if is_alarm_time(distance) {
            return false;
        }
        self.read(ALARM) == Some(distance)
            || (self.set(ALARM, distance) && self.read(ALARM) == Some(distance))
    }

    // The service holds the clock lock throughout the exchange. A failed
    // request or malformed acknowledgement must allow an immediate retry.
    fn update(
        &mut self,
        history: &mut WriteLimiter,
        seconds: u64,
        ns: u32,
        now: u64,
        written: &mut u32,
    ) -> Change {
        let (decision, target) = history.evaluate_utc(seconds, ns, now);
        match decision {
            WriteDecision::RejectInvalid => Change::Invalid,
            WriteDecision::Debounced => Change::Deferred,
            WriteDecision::Write => {
                if !self.set(TIME, target) {
                    return Change::Failed;
                }
                history.record_write(target, now);
                *written = target;
                Change::Stored
            }
        }
    }
}

impl<T: Transport> Clock for T {}

// The clock lock protects all fields, including writes before timed takes
// over the calendar. The monotonic epoch is immutable after registration.
#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub(crate) struct Calendar {
    history: WriteLimiter,
    pub offset: i64,
    rejected: u32,
    running: bool,
    unsaved: bool,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Calendar>() == 32 && align_of::<Calendar>() == 8);
    assert!(offset_of!(Calendar, history) == 0 && offset_of!(Calendar, offset) == 16);
    assert!(offset_of!(Calendar, rejected) == 24 && offset_of!(Calendar, running) == 28);
    assert!(offset_of!(Calendar, unsaved) == 29);
};

#[repr(C)]
pub(crate) struct Origin {
    pub base_usecs: u64,
    pub start: u32,
}

#[repr(C)]
pub(crate) struct StoreResult {
    pub written: u32,
    pub change: Change,
    pub warn_unsaved: bool,
    pub warn_invalid: bool,
}

pub(crate) enum Adjustment {
    Time(u64, u32),
    Offset(i64),
}

impl Calendar {
    pub fn begin(&mut self, clock: &mut impl Clock, time: Sample, current: u64) -> Origin {
        self.running = true;
        if !time.valid {
            return Origin {
                base_usecs: current,
                start: 0,
            };
        }
        let start = clock.start(time);
        self.offset = i64::from(start) * USEC_PER_SEC as i64;
        Origin {
            base_usecs: u64::from(time.raw - start) * USEC_PER_SEC,
            start,
        }
    }

    pub fn store(
        &mut self,
        clock: &mut impl Clock,
        adjustment: Adjustment,
        monotonic: impl FnOnce() -> u64,
        now: impl FnOnce() -> u64,
        publish: impl FnOnce(u32),
    ) -> StoreResult {
        let mut result = StoreResult {
            written: 0,
            change: Change::Invalid,
            warn_unsaved: false,
            warn_invalid: false,
        };
        let (seconds, ns) = match adjustment {
            Adjustment::Offset(value) => {
                // A sysctl write sets the offset even when the resulting
                // calendar time is out of range. Do not count that as a
                // rejected PMIC write if conversion itself failed.
                self.offset = value;
                let Some(time) = to_calendar(value, monotonic()) else {
                    return result;
                };
                time
            }
            Adjustment::Time(seconds, ns) => {
                if self.running {
                    self.offset = from_calendar(seconds, ns, monotonic());
                }
                (seconds, ns)
            }
        };
        result.change = clock.update(&mut self.history, seconds, ns, now(), &mut result.written);
        if matches!(result.change, Change::Stored) {
            publish(result.written);
        }
        // Retry every permitted start, including a debounced time write.
        // Only the first failure is logged during this boot.
        if self.running
            && matches!(result.change, Change::Stored | Change::Deferred)
            && !clock.save_start(self.offset)
        {
            result.warn_unsaved = !self.unsaved;
            self.unsaved = true;
        }
        if matches!(result.change, Change::Invalid) && self.rejected < 8 {
            self.rejected += 1;
            result.warn_invalid = true;
        }
        result
    }
}
