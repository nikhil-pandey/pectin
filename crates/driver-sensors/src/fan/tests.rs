//! Stock Pi 5 workload from tests/drivers/fan_test.cpp. Firmware discovery still uses the local DTBs.

use super::*;
use crate::smc::{Directory, Key, Keys, Kind, attributes, target_rpm};

const fn step(enter: u32, level: u32) -> Step {
    Step {
        enter,
        hysteresis: 5_000,
        level,
    }
}

const STOCK: Config = Config {
    route: 3, // Route::Connector
    tach: true,
    valid: true,
    steps: [
        step(50_000, 75),
        step(60_000, 125),
        step(67_500, 175),
        step(75_000, 250),
    ],
    period_ns: 41_566,
    poll_ms: 1000,
    critical: 110_000,
};

// The native service supplies this catalogue from drivers/sensors/smc_keys.hpp.
const fn key(
    code: &[u8; 4],
    data_type: &[u8; 4],
    size: u32,
    kind: Kind,
    require_nvme: bool,
    require_fan: bool,
) -> Key {
    Key {
        code: u32::from_be_bytes(*code),
        data_type: u32::from_be_bytes(*data_type),
        size,
        kind,
        require_nvme,
        require_fan,
    }
}

const KEYS: Keys = [
    key(b"#KEY", b"ui32", 4, Kind::KeyCount, false, false),
    key(b"Tp01", b"flt ", 4, Kind::SocTempFlt, false, false),
    key(b"Tp05", b"flt ", 4, Kind::SocTempFlt, false, false),
    key(b"TC0P", b"sp78", 2, Kind::SocTempSp78, false, false),
    key(b"TC0D", b"sp78", 2, Kind::SocTempSp78, false, false),
    key(b"Tg0f", b"flt ", 4, Kind::SocTempFlt, false, false),
    key(b"TH0A", b"flt ", 4, Kind::NvmeTempFlt, true, false),
    key(b"VD0R", b"flt ", 4, Kind::VddCoreVolt, false, false),
    key(b"ID0R", b"flt ", 4, Kind::VddCoreCurr, false, false),
    key(b"FNum", b"ui8 ", 1, Kind::FanNum, false, false),
    key(b"F0Ac", b"flt ", 4, Kind::FanActualRpm, false, true),
    key(b"F0Tg", b"flt ", 4, Kind::FanTargetRpm, false, true),
    key(b"F0md", b"ui8 ", 1, Kind::FanMode, false, true),
];

fn directory(fan: &Telemetry) -> Directory<'_> {
    Directory {
        keys: &KEYS,
        has_nvme: false,
        fan,
    }
}

#[test]
fn smc_fan_directory() {
    let mut fan = Telemetry::default();
    let keys = directory(&fan);
    let count = keys.count();
    assert_eq!(keys.by_code(u32::from_be_bytes(*b"FNum")).unwrap().size, 1);
    assert!(keys.by_code(u32::from_be_bytes(*b"F0Ac")).is_none());
    assert!(keys.by_code(u32::from_be_bytes(*b"F0md")).is_none());
    assert!(keys.by_index(count).is_none());

    fan.active = true;
    fan.automatic = true;
    assert_eq!(directory(&fan).count(), count + 1);
    assert_eq!(attributes(Kind::FanMode, &fan), 0x80);
    fan.measured = true;
    let keys = directory(&fan);
    assert_eq!(keys.count(), count + 2);
    let actual = keys.by_code(u32::from_be_bytes(*b"F0Ac")).unwrap();
    assert_eq!(actual.data_type, u32::from_be_bytes(*b"flt "));
    assert_eq!(attributes(actual.kind, &fan), 0x84);

    fan.controllable = true;
    let keys = directory(&fan);
    assert_eq!(keys.count(), count + 3);
    let mode = keys.by_code(u32::from_be_bytes(*b"F0md")).unwrap();
    assert_eq!((mode.size, attributes(mode.kind, &fan)), (1, 0xd0));
    let target = keys.by_code(u32::from_be_bytes(*b"F0Tg")).unwrap();
    assert_eq!((target.size, attributes(target.kind, &fan)), (4, 0xd4));
    for code in [b"F0Mn", b"F0Mx", b"F0Md", b"F0ID"] {
        assert!(keys.by_code(u32::from_be_bytes(*code)).is_none());
    }
    for i in 0..count + 3 {
        let key = keys.by_index(i).unwrap();
        assert!(core::ptr::eq(keys.by_code(key.code).unwrap(), key));
    }
    assert_eq!(target_rpm(u32::from_le_bytes([0, 0xd0, 0x10, 0x45])), 2317);
    assert_eq!(target_rpm(u32::from_le_bytes([0, 0, 0xc0, 0x7f])), 0);
    assert_eq!(target_rpm(u32::from_le_bytes([0, 0, 0x80, 0xbf])), 0);
}

#[test]
fn trip_hysteresis_and_pwm_rounding() {
    let mut trips = Trips::default();
    let mut previous = 0;
    for step in &STOCK.steps {
        assert_eq!(trips.update(&STOCK, step.enter - 1), previous);
        assert_eq!(trips.update(&STOCK, step.enter), step.level);
        assert_eq!(
            trips.update(&STOCK, step.enter - step.hysteresis),
            step.level
        );
        assert_eq!(
            trips.update(&STOCK, step.enter - step.hysteresis - 1),
            previous
        );
        previous = step.level;
    }
    assert_eq!(trips.update(&STOCK, 80_000), 250);
    assert_eq!(trips.update(&STOCK, 40_000), 0);
    for (level, ticks) in [(0, 0), (255, 2078), (75, 611), (125, 1019)] {
        assert_eq!(pwm_ticks(STOCK.period_ns, level), ticks);
    }
}

const A: usize = 1;
const B: usize = 2;

impl Controller {
    fn mode(&mut self, client: usize, value: u32) -> RequestResult {
        self.request(client, true, value, true)
    }

    fn target(&mut self, rpm: u32) -> RequestResult {
        self.request(A, false, rpm, true)
    }

    // Repeated samples in the original trace all occur below the throttle thresholds.
    fn repeat(&mut self, count: usize, temp: u32, rpm: u32) {
        for _ in 0..count {
            self.sample(&STOCK, temp, rpm, false);
        }
    }
}

#[test]
fn manual_ownership_feedback_and_recovery() {
    use RequestResult::*;
    let mut ctrl = Controller::default();
    assert_eq!(ctrl.mode(A, 1), Unavailable);
    ctrl.repeat(5, 51_000, 3100);
    assert!(!ctrl.state.controllable);
    ctrl.repeat(5, 62_000, 5400);
    assert!(ctrl.state.controllable);
    ctrl.sample(&STOCK, 52_000, 5400, false);
    assert_eq!(ctrl.request(A, true, 1, false), Denied);
    assert_eq!(ctrl.mode(A, 2), Invalid);
    assert_eq!(ctrl.target(4300), Denied);
    assert_eq!(ctrl.mode(A, 1), Success);
    assert_eq!(ctrl.mode(B, 1), Busy);
    assert_eq!(ctrl.mode(B, 0), Busy);
    for rpm in [0, 3099, 5401] {
        assert_eq!(ctrl.target(rpm), Invalid);
    }
    assert_eq!(ctrl.target(5400), Success);
    ctrl.sample(&STOCK, 51_000, 3100, false);
    assert!(ctrl.state.manual);
    assert_eq!((ctrl.state.duty, ctrl.state.requested_rpm), (125, 5400));
    assert_eq!(ctrl.target(5000), Success);
    ctrl.sample(&STOCK, 51_000, 5400, false);
    assert_eq!(ctrl.state.duty, 100);
    ctrl.repeat(3, 51_000, 5400);
    assert_eq!(ctrl.state.duty, 87);
    ctrl.repeat(3, 51_000, 4300);
    assert_eq!(ctrl.state.duty, 94);
    ctrl.repeat(4, 51_000, 4950);
    assert_eq!(ctrl.state.duty, 94);
    ctrl.sample(&STOCK, 70_000, 4800, false);
    assert_eq!(ctrl.state.duty, 175);
    ctrl.release(B);
    assert!(ctrl.state.manual);
    ctrl.release(A);
    ctrl.sample(&STOCK, 51_000, 4700, false);
    assert!(!ctrl.state.manual);
    assert_eq!((ctrl.state.duty, ctrl.state.requested_rpm), (75, 0));
    assert_eq!(ctrl.mode(A, 1), Success);
    assert_eq!(ctrl.mode(A, 0), Success);

    ctrl.repeat(7, 40_000, 0);
    assert_eq!(ctrl.condition, Condition::Stopped);
    assert_eq!(ctrl.state.duty, 0);
    ctrl.repeat(4, 60_000, 0);
    assert_eq!(ctrl.condition, Condition::MissingFeedback);
    assert_eq!(ctrl.state.duty, 255);
    ctrl.sample(&STOCK, 62_000, 5000, false);
    assert_eq!(ctrl.state.duty, 125);
    assert_eq!(ctrl.mode(A, 1), Success);
    ctrl.sample(&STOCK, 0, 5000, false);
    assert_eq!(ctrl.state.duty, 125);
    ctrl.sample(&STOCK, u32::MAX, 5000, true);
    assert_eq!(ctrl.state.duty, 255);
    assert!(!ctrl.state.manual && !ctrl.state.controllable);

    // The mailbox clock policy remains throttled at 73 C after reaching 82 C.
    ctrl.sample(&STOCK, 82_000, u32::MAX, true);
    assert_eq!(ctrl.state.duty, 255);
    assert!(!ctrl.state.measured);
    ctrl.sample(&STOCK, 73_000, 6000, true);
    assert_eq!(ctrl.state.duty, 255);
    ctrl.sample(&STOCK, 50_000, 5000, false);
    assert_eq!(ctrl.state.duty, 75);
}

#[test]
fn cold_start_and_unstable_tachometer() {
    let mut cold = Controller::default();
    cold.sample(&STOCK, 0, u32::MAX, false);
    assert_eq!(cold.state.duty, 255);
    assert!(!cold.state.controllable);
    cold.sample(&STOCK, 40_000, 0, false);
    assert_eq!(cold.state.duty, 0);
    cold.repeat(10, 52_000, 0);
    assert!(!cold.state.controllable);
    assert_eq!(cold.condition, Condition::Unobserved);
    for i in 0..10 {
        cold.sample(&STOCK, 52_000, if i % 2 == 1 { 3000 } else { 3900 }, false);
    }
    assert_eq!(cold.range.low.duty, 0);
    cold.sample(&STOCK, STOCK.critical, 3500, true);
    assert_eq!(cold.state.duty, 255);
    assert_eq!(cold.condition, Condition::Emergency);
}

#[test]
fn thermal_override_releases_manual_control() {
    let mut thermal = Controller::default();
    thermal.repeat(5, 50_000, 3000);
    thermal.repeat(5, 68_000, 7500);
    assert_eq!(thermal.mode(A, 1), RequestResult::Success);
    assert_eq!(thermal.target(3000), RequestResult::Success);
    thermal.sample(&STOCK, 76_000, 7500, false);
    assert_eq!(
        (thermal.state.duty, thermal.state.requested_rpm),
        (250, 3000)
    );
    thermal.sample(&STOCK, 83_000, 9000, true);
    assert_eq!(thermal.state.duty, 255);
    assert!(!thermal.state.manual);
    assert_eq!(thermal.owner, 0);
    assert_eq!(thermal.mode(B, 1), RequestResult::Unavailable);
}

#[test]
fn temperature_filter() {
    let mut filtered = 0;
    assert_eq!(filter(&mut filtered, 58_000, STOCK.critical), 58_000);
    assert!(filter(&mut filtered, 61_000, STOCK.critical) < 60_000);
    for _ in 0..10 {
        filter(&mut filtered, 61_000, STOCK.critical);
    }
    assert!(filtered >= 60_500);
    assert_eq!(filter(&mut filtered, 76_000, STOCK.critical), 76_000);
    assert_eq!(filter(&mut filtered, 0, STOCK.critical), 0);
}

#[test]
fn pwm_slew_limiter() {
    let mut current = slew(0, 125, false);
    assert_eq!(current, 75);
    current = slew(current, 125, false);
    assert_eq!(current, 85);
    for _ in 0..4 {
        current = slew(current, 125, false);
    }
    assert_eq!(current, 125);
    current = slew(current, 75, false);
    assert_eq!(current, 117);
    for _ in 0..8 {
        current = slew(current, 75, false);
    }
    assert_eq!(current, 75);
    for _ in 0..6 {
        current = slew(current, 0, false);
    }
    assert_eq!(current, 0);
    current = slew(current, 255, false);
    assert_eq!(current, 255);
    assert_eq!(slew(current, 75, true), 75);
}
