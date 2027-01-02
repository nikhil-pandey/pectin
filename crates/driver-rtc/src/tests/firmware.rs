//! Simulated PMIC, recorded replies and boot sessions from tests/drivers/rtc_host_test.cpp at 3ed2fff8.
#![forbid(unsafe_code)]

use crate::battery::report;
use crate::clock::{Adjustment, Calendar, Change, Clock, Sample, Snapshot, WriteLimiter};
use crate::mailbox::{
    ALARM, ALARM_ENABLE, BATTERY, CHARGE, CHARGE_MAX, Frame, Reply, TIME, Transport, response,
};

// The original register bank used these firmware values independently of the driver.
const MIN_EPOCH: u32 = 1_704_067_200;
const SET_RTC: u32 = 0x0003_8087;

// Replay each recorded reply through the production read and write operations
// as well as the standalone parser. Missing replies and firmware errors fail
// the transfer before the tag is inspected, just as in the VideoCore channel.
struct Replay<'a>(Option<&'a Frame>);

impl Transport for Replay<'_> {
    fn send(&mut self, frame: &mut Frame) -> Reply {
        let Some(reply) = self.0 else {
            return Reply::Failed;
        };
        *frame = *reply;
        if frame[1] == 0x8000_0000 {
            Reply::Received
        } else {
            Reply::Failed
        }
    }

    fn failure(&mut self, _: bool, _: u32, _: u32, _: bool, _: &Frame) {}
}

pub(super) fn check_get(frame: Option<&Frame>, expected: Option<u32>) {
    assert_eq!(response(false, frame), expected);
    let sample = Replay(frame).sample();
    assert_eq!(sample.readable.then_some(sample.raw), expected);
}

pub(super) fn check_set(frame: Option<&Frame>, expected: bool) {
    assert_eq!(response(true, frame).is_some(), expected);
    let result = Calendar::default().store(
        &mut Replay(frame),
        Adjustment::Time(1_796_842_731, 0),
        || 0,
        || 0,
        |_| {},
    );
    assert_eq!(result.change == Change::Stored, expected);
}

#[derive(Default)]
struct Registers {
    values: [u32; 8],
    reads: u32,
    writes: u32,
    missing: u32,
    fail: bool,
}

impl Transport for Registers {
    fn send(&mut self, frame: &mut Frame) -> Reply {
        let reg = frame[5];
        if frame[2] == SET_RTC {
            assert!(matches!(reg, TIME | ALARM | CHARGE));
            self.writes += 1;
            if self.fail {
                return Reply::Failed;
            }
            self.values[reg as usize] = frame[6];
        } else {
            assert!(reg < 8);
            self.reads += 1;
            if self.missing & (1 << reg) != 0 {
                return Reply::Failed;
            }
            frame[6] = self.values[reg as usize];
        }
        frame[1] = 0x8000_0000;
        frame[4] = 0x8000_0008;
        Reply::Received
    }

    fn failure(&mut self, _: bool, _: u32, _: u32, _: bool, _: &Frame) {}
}

impl Registers {
    fn snapshot(&mut self) -> Snapshot {
        let mut state = Snapshot::default();
        self.inspect(&mut state);
        state
    }

    fn power_loss(&mut self) {
        for reg in [TIME, ALARM, ALARM_ENABLE] {
            self.values[reg as usize] = 0;
        }
    }
}

fn seconds(time: &Sample) -> Option<u32> {
    time.valid.then_some(time.raw)
}

#[test]
fn clock() {
    // Exercise the direct register update and the complete calendar transaction.
    let mut history = WriteLimiter::default();
    check_clock(|clock, seconds, ns, now, written| {
        clock.update(&mut history, seconds, ns, now, written)
    });

    let mut calendar = Calendar::default();
    check_clock(|clock, seconds, ns, now, written| {
        let result = calendar.store(clock, Adjustment::Time(seconds, ns), || 0, || now, |_| {});
        if result.change == Change::Stored {
            *written = result.written;
        }
        result.change
    });
}

fn check_clock(mut update: impl FnMut(&mut Registers, u64, u32, u64, &mut u32) -> Change) {
    let mut clock = Registers {
        missing: 1 << TIME,
        ..Default::default()
    };
    let state = clock.snapshot();
    assert!(!state.time.readable);
    assert_eq!(seconds(&state.time).unwrap_or(0), 0);
    assert_eq!(clock.reads, 1);

    clock.missing = (1 << CHARGE_MAX) | (1 << ALARM_ENABLE);
    clock.values[BATTERY as usize] = 3_000_000;
    let state = clock.snapshot();
    assert!(state.time.readable && seconds(&state.time).is_none());
    assert!(report(&state.battery, &mut []).present);
    assert!(!state.battery.chg_range_ok && !state.alarm_known);

    let mut written = 1;
    let future = 2_500_000_000;
    assert_eq!(
        update(&mut clock, u64::MAX, 0, 0, &mut written),
        Change::Invalid
    );
    assert_eq!(clock.writes, 0);
    clock.fail = true;
    assert_eq!(
        update(&mut clock, future, 500_000_000, 10, &mut written),
        Change::Failed
    );
    assert_eq!((written, clock.writes), (1, 1));
    clock.fail = false;
    assert_eq!(
        update(&mut clock, future, 500_000_000, 11, &mut written),
        Change::Stored
    );
    assert_eq!(written, future as u32 + 1);
    assert_eq!(seconds(&clock.sample()), Some(written));
    assert_eq!(
        update(&mut clock, future, 0, 12, &mut written),
        Change::Deferred
    );
    assert_eq!(clock.writes, 2);

    clock.missing = 0;
    clock.values[ALARM_ENABLE as usize] = 1;
    let state = clock.snapshot();
    assert!(seconds(&state.time).is_some() && state.alarm_known);
    assert_eq!(state.alarm, 1);
    assert!(state.battery.chg_range_ok);
    clock.values[ALARM_ENABLE as usize] = 0;
    assert_eq!(clock.snapshot().alarm, 0);

    let before = clock.writes;
    assert!(clock.charge(3_000_000));
    assert_eq!(clock.writes, before + 1);
    assert_eq!(clock.snapshot().battery.chg_uv, 3_000_000);
    assert!(clock.charge(3_000_000));
    assert_eq!(clock.writes, before + 1);
    assert!(clock.charge(0));
    assert_eq!(clock.values[CHARGE as usize], 0);
    assert_eq!(clock.writes, before + 2);
    clock.fail = true;
    assert!(!clock.charge(3_000_000));
}

#[derive(Default)]
struct Session {
    state: Calendar,
    base: u64,
    up: u64,
    offset: i64,
}

impl Session {
    fn boot(clock: &mut Registers) -> Self {
        let time = clock.sample();
        let mut state = Calendar::default();
        let origin = state.begin(clock, time, 0);
        Self {
            base: origin.base_usecs / 1_000_000,
            offset: state.offset,
            state,
            up: 0,
        }
    }

    fn monotonic(&self) -> u64 {
        self.base + self.up
    }

    fn calendar(&self) -> i64 {
        self.offset / 1_000_000 + self.monotonic() as i64
    }

    fn run(&mut self, clock: &mut Registers, elapsed: u32) {
        self.up += u64::from(elapsed);
        clock.values[TIME as usize] += elapsed;
    }

    fn set(&mut self, clock: &mut Registers, now: u32) {
        let monotonic = self.monotonic();
        let result = self.state.store(
            clock,
            Adjustment::Time(now.into(), 0),
            || monotonic * 1_000_000,
            || self.up * 1_000_000,
            |_| {},
        );
        assert_ne!(result.change, Change::Invalid);
        self.offset = self.state.offset;
    }

    fn restart(&self, clock: &mut Registers) -> Self {
        clock.values[TIME as usize] += 20;
        let next = Self::boot(clock);
        assert_eq!(next.monotonic(), self.monotonic() + 20);
        assert_eq!(next.offset, self.offset);
        assert_eq!(next.calendar(), self.calendar() + 20);
        next
    }
}

#[test]
fn starts() {
    let mut clock = Registers::default();
    let now = 1_798_168_540;
    clock.power_loss();
    clock.values[TIME as usize] = now;
    let mut first = Session::boot(&mut clock);
    assert_eq!(first.calendar(), i64::from(now));
    assert_eq!(first.monotonic(), u64::from(now - MIN_EPOCH));
    first.run(&mut clock, 100);
    first.restart(&mut clock);

    // Recover network time after power loss, then correct a three-year clock error.
    clock.power_loss();
    let mut lost = Session::boot(&mut clock);
    assert_eq!((lost.monotonic(), lost.offset), (0, 0));
    lost.run(&mut clock, 346);
    lost.set(&mut clock, now);
    assert_eq!(lost.calendar(), i64::from(now));
    assert_eq!(clock.values[ALARM as usize], now - 346 - MIN_EPOCH);
    lost.run(&mut clock, 30_000);
    let mut second = lost.restart(&mut clock);
    second.run(&mut clock, 60);
    let mut ahead = second.restart(&mut clock);
    ahead.set(&mut clock, now - 94_101_340);
    assert_eq!(ahead.calendar(), i64::from(now - 94_101_340));
    ahead.run(&mut clock, 10);
    ahead.restart(&mut clock);

    clock.power_loss();
    let mut none = Session::boot(&mut clock);
    none.run(&mut clock, 50);
    assert_eq!(Session::boot(&mut clock).monotonic(), 0);
    assert_eq!(clock.values[ALARM as usize], 0);

    // Preserve another system's alarm. Neither an alarm date nor a future start is a boot offset.
    clock.values[TIME as usize] = now;
    clock.values[ALARM as usize] = now - 5;
    clock.values[ALARM_ENABLE as usize] = 1;
    let mut other = Session::boot(&mut clock);
    assert_eq!(other.monotonic(), u64::from(now - MIN_EPOCH));
    other.set(&mut clock, now + 100);
    assert_eq!(clock.values[ALARM as usize], now - 5);
    clock.values[ALARM_ENABLE as usize] = 0;
    assert_eq!(
        Session::boot(&mut clock).monotonic(),
        u64::from(now + 100 - MIN_EPOCH)
    );
    clock.values[ALARM as usize] = now + 200 - MIN_EPOCH;
    assert_eq!(
        Session::boot(&mut clock).monotonic(),
        u64::from(now + 100 - MIN_EPOCH)
    );

    let offset = i64::from(now) * 1_000_000;
    assert!(clock.save_start(offset));
    let before = clock.writes;
    assert!(clock.save_start(offset - 400_000));
    assert_eq!(clock.writes, before);
    clock.fail = true;
    assert!(!clock.save_start(offset + 2_000_000));
    clock.fail = false;
    assert!(!clock.save_start(0));
    assert!(!clock.save_start(-5_000_000));
}
