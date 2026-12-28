//! Simulated PMIC and boot sessions from tests/drivers/rtc_host_test.cpp.
#![forbid(unsafe_code)]

use crate::battery::is_battery_present;
use crate::clock::{
    Firmware, MIN_EPOCH, Sample, Snapshot, WriteDecision, WriteLimiter, epoch, from_calendar,
};
use crate::mailbox::{ALARM, ALARM_ENABLE, BATTERY, CHARGE, CHARGE_MAX, TIME};
use core::cell::RefCell;

#[derive(Default)]
struct Registers {
    values: [u32; 8],
    reads: u32,
    writes: u32,
    missing: u32,
    fail: bool,
}

// The callback ABI has no context argument. Keep each test's register bank on its own thread.
std::thread_local! {
    static REGISTERS: RefCell<Registers> = RefCell::default();
}

extern "C" fn get(reg: u32, out: &mut u32) -> bool {
    assert!(reg < 8);
    REGISTERS.with_borrow_mut(|bank| {
        bank.reads += 1;
        if bank.missing & (1 << reg) != 0 {
            return false;
        }
        *out = bank.values[reg as usize];
        true
    })
}

extern "C" fn set(reg: u32, value: u32) -> bool {
    assert!(matches!(reg, TIME | ALARM | CHARGE));
    REGISTERS.with_borrow_mut(|bank| {
        bank.writes += 1;
        if bank.fail {
            return false;
        }
        bank.values[reg as usize] = value;
        true
    })
}

const CLOCK: Firmware = Firmware { get, set };

fn register(reg: u32) -> u32 {
    REGISTERS.with_borrow(|bank| bank.values[reg as usize])
}

fn set_register(reg: u32, value: u32) {
    REGISTERS.with_borrow_mut(|bank| bank.values[reg as usize] = value);
}

fn writes() -> u32 {
    REGISTERS.with_borrow(|bank| bank.writes)
}

fn inspect() -> Snapshot {
    let mut state = Snapshot::default();
    CLOCK.inspect(&mut state);
    state
}

fn seconds(time: &Sample) -> Option<u32> {
    if time.readable {
        epoch(time.raw.into(), 0)
    } else {
        None
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Change {
    Invalid,
    Deferred,
    Stored,
    Failed,
}

// Mirror the native owner's commit point in native/rtc_policy.hpp.
fn update(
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
            if !set(TIME, target) {
                return Change::Failed;
            }
            history.record_write(target, now);
            *written = target;
            Change::Stored
        }
    }
}

#[test]
fn clock() {
    REGISTERS.replace(Registers {
        missing: 1 << TIME,
        ..Default::default()
    });
    let state = inspect();
    assert!(!state.time.readable);
    assert_eq!(seconds(&state.time).unwrap_or(0), 0);
    assert_eq!(REGISTERS.with_borrow(|bank| bank.reads), 1);

    REGISTERS.with_borrow_mut(|bank| bank.missing = (1 << CHARGE_MAX) | (1 << ALARM_ENABLE));
    set_register(BATTERY, 3_000_000);
    let state = inspect();
    assert!(state.time.readable && seconds(&state.time).is_none());
    assert!(is_battery_present(&state.battery));
    assert!(!state.battery.chg_range_ok && !state.alarm_known);

    let mut history = WriteLimiter::default();
    let mut written = 1;
    let future = 2_500_000_000;
    assert_eq!(
        update(&mut history, u64::MAX, 0, 0, &mut written),
        Change::Invalid
    );
    assert_eq!(writes(), 0);
    REGISTERS.with_borrow_mut(|bank| bank.fail = true);
    assert_eq!(
        update(&mut history, future, 500_000_000, 10, &mut written),
        Change::Failed
    );
    assert_eq!((written, writes()), (1, 1));
    REGISTERS.with_borrow_mut(|bank| bank.fail = false);
    assert_eq!(
        update(&mut history, future, 500_000_000, 11, &mut written),
        Change::Stored
    );
    assert_eq!(written, future as u32 + 1);
    assert_eq!(seconds(&CLOCK.sample()), Some(written));
    assert_eq!(
        update(&mut history, future, 0, 12, &mut written),
        Change::Deferred
    );
    assert_eq!(writes(), 2);

    REGISTERS.with_borrow_mut(|bank| bank.missing = 0);
    set_register(ALARM_ENABLE, 1);
    let state = inspect();
    assert!(seconds(&state.time).is_some() && state.alarm_known);
    assert_eq!(state.alarm, 1);
    assert!(state.battery.chg_range_ok);
    set_register(ALARM_ENABLE, 0);
    assert_eq!(inspect().alarm, 0);

    let before = writes();
    assert!(CLOCK.charge(3_000_000));
    assert_eq!(writes(), before + 1);
    assert_eq!(inspect().battery.chg_uv, 3_000_000);
    assert!(CLOCK.charge(3_000_000));
    assert_eq!(writes(), before + 1);
    assert!(CLOCK.charge(0));
    assert_eq!(register(CHARGE), 0);
    assert_eq!(writes(), before + 2);
    REGISTERS.with_borrow_mut(|bank| bank.fail = true);
    assert!(!CLOCK.charge(3_000_000));
    REGISTERS.with_borrow_mut(|bank| bank.fail = false);
}

#[derive(Default)]
struct Session {
    history: WriteLimiter,
    base: u64,
    up: u64,
    offset: i64,
}

impl Session {
    fn boot() -> Self {
        let time = CLOCK.sample();
        let Some(raw) = seconds(&time) else {
            return Self::default();
        };
        let start = CLOCK.start(time);
        Self {
            base: u64::from(raw - start),
            offset: i64::from(start) * 1_000_000,
            ..Default::default()
        }
    }

    fn monotonic(&self) -> u64 {
        self.base + self.up
    }

    fn calendar(&self) -> i64 {
        self.offset / 1_000_000 + self.monotonic() as i64
    }

    fn run(&mut self, elapsed: u32) {
        self.up += u64::from(elapsed);
        set_register(TIME, register(TIME) + elapsed);
    }

    fn set(&mut self, now: u32) {
        self.offset = from_calendar(now.into(), 0, self.monotonic() * 1_000_000);
        let mut written = 0;
        assert_ne!(
            update(
                &mut self.history,
                now.into(),
                0,
                self.up * 1_000_000,
                &mut written
            ),
            Change::Invalid
        );
        CLOCK.save_start(self.offset);
    }

    fn restart(&self) -> Self {
        set_register(TIME, register(TIME) + 20);
        let next = Self::boot();
        assert_eq!(next.monotonic(), self.monotonic() + 20);
        assert_eq!(next.offset, self.offset);
        assert_eq!(next.calendar(), self.calendar() + 20);
        next
    }
}

fn power_loss() {
    for reg in [TIME, ALARM, ALARM_ENABLE] {
        set_register(reg, 0);
    }
}

#[test]
fn starts() {
    REGISTERS.replace(Registers::default());
    let now = 1_798_168_540;
    power_loss();
    set_register(TIME, now);
    let mut first = Session::boot();
    assert_eq!(first.calendar(), i64::from(now));
    assert_eq!(first.monotonic(), u64::from(now - MIN_EPOCH));
    first.run(100);
    first.restart();

    // Recover network time after power loss, then correct a three-year clock error.
    power_loss();
    let mut lost = Session::boot();
    assert_eq!((lost.monotonic(), lost.offset), (0, 0));
    lost.run(346);
    lost.set(now);
    assert_eq!(lost.calendar(), i64::from(now));
    assert_eq!(register(ALARM), now - 346 - MIN_EPOCH);
    lost.run(30_000);
    let mut second = lost.restart();
    second.run(60);
    let mut ahead = second.restart();
    ahead.set(now - 94_101_340);
    assert_eq!(ahead.calendar(), i64::from(now - 94_101_340));
    ahead.run(10);
    ahead.restart();

    power_loss();
    let mut none = Session::boot();
    none.run(50);
    assert_eq!(Session::boot().monotonic(), 0);
    assert_eq!(register(ALARM), 0);

    // Preserve another system's alarm. Neither an alarm date nor a future start is a boot offset.
    set_register(TIME, now);
    set_register(ALARM, now - 5);
    set_register(ALARM_ENABLE, 1);
    let mut other = Session::boot();
    assert_eq!(other.monotonic(), u64::from(now - MIN_EPOCH));
    other.set(now + 100);
    assert_eq!(register(ALARM), now - 5);
    set_register(ALARM_ENABLE, 0);
    assert_eq!(
        Session::boot().monotonic(),
        u64::from(now + 100 - MIN_EPOCH)
    );
    set_register(ALARM, now + 200 - MIN_EPOCH);
    assert_eq!(
        Session::boot().monotonic(),
        u64::from(now + 100 - MIN_EPOCH)
    );

    let offset = i64::from(now) * 1_000_000;
    assert!(CLOCK.save_start(offset));
    let before = writes();
    assert!(CLOCK.save_start(offset - 400_000));
    assert_eq!(writes(), before);
    REGISTERS.with_borrow_mut(|bank| bank.fail = true);
    assert!(!CLOCK.save_start(offset + 2_000_000));
    REGISTERS.with_borrow_mut(|bank| bank.fail = false);
    assert!(!CLOCK.save_start(0));
    assert!(!CLOCK.save_start(-5_000_000));
}
