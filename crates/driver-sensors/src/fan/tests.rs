//! Pi 5 controller and firmware traces from tests/drivers/fan_test.cpp at d5f88acc.

use super::*;
use crate::cooling::discover;
use crate::smc::{Directory, Kind, attributes, target_rpm};
use pectin_platform_firmware::Tree;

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

fn directory(fan: &Telemetry) -> Directory<'_> {
    Directory {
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

// Check the trip logic in isolation and the floor applied by the polling path.
fn trip_checker(config: &Config) -> impl FnMut(u32, u32) {
    let mut trips = Trips::default();
    let mut control = Controller::default();
    move |temp, level| {
        assert_eq!(trips.update(config, temp), level);
        control.poll(config, temp, u32::MAX);
        assert_eq!(control.floor, level);
    }
}

#[test]
fn trip_hysteresis_and_pwm_rounding() {
    check_trips(&STOCK);
}

fn check_trips(config: &Config) {
    let mut check = trip_checker(config);
    let mut previous = 0;
    for step in &config.steps {
        check(step.enter - 1, previous);
        check(step.enter, step.level);
        check(step.enter - step.hysteresis, step.level);
        check(step.enter - step.hysteresis - 1, previous);
        previous = step.level;
    }
    check(80_000, 250);
    check(40_000, 0);
    for (level, ticks) in [(0, 0), (255, 2078), (75, 611), (125, 1019)] {
        assert_eq!(pwm_ticks(config.period_ns, level), ticks);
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

    // The traces already supply filtered temperatures. Reset the filter for
    // each sample while retaining all controller and throttle history.
    fn poll(&mut self, config: &Config, temp: u32, rpm: u32) {
        PollState::default().update(
            self,
            config,
            PollSample {
                temp,
                rpm,
                temp_ok: true,
                pwm_ok: true,
                initial: false,
            },
        );
    }

    fn repeat(&mut self, config: &Config, count: usize, temp: u32, rpm: u32) {
        for _ in 0..count {
            self.poll(config, temp, rpm);
        }
    }
}

#[test]
fn manual_ownership_feedback_and_recovery() {
    check_manual_control(&STOCK);
}

fn check_manual_control(config: &Config) {
    use RequestResult::*;
    let mut ctrl = Controller::default();
    assert_eq!(ctrl.mode(A, 1), Unavailable);
    ctrl.repeat(config, 5, 51_000, 3100);
    assert!(!ctrl.state.controllable);
    ctrl.repeat(config, 5, 62_000, 5400);
    assert!(ctrl.state.controllable);
    ctrl.poll(config, 52_000, 5400);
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
    ctrl.poll(config, 51_000, 3100);
    assert!(ctrl.state.manual);
    assert_eq!((ctrl.state.duty, ctrl.state.requested_rpm), (125, 5400));
    assert_eq!(ctrl.target(5000), Success);
    ctrl.poll(config, 51_000, 5400);
    assert_eq!(ctrl.state.duty, 100);
    ctrl.repeat(config, 3, 51_000, 5400);
    assert_eq!(ctrl.state.duty, 87);
    ctrl.repeat(config, 3, 51_000, 4300);
    assert_eq!(ctrl.state.duty, 94);
    ctrl.repeat(config, 4, 51_000, 4950);
    assert_eq!(ctrl.state.duty, 94);
    ctrl.poll(config, 70_000, 4800);
    assert_eq!(ctrl.state.duty, 175);
    ctrl.release(B);
    assert!(ctrl.state.manual);
    ctrl.release(A);
    ctrl.poll(config, 51_000, 4700);
    assert!(!ctrl.state.manual);
    assert_eq!((ctrl.state.duty, ctrl.state.requested_rpm), (75, 0));
    assert_eq!(ctrl.mode(A, 1), Success);
    assert_eq!(ctrl.mode(A, 0), Success);

    ctrl.repeat(config, 7, 40_000, 0);
    assert_eq!(ctrl.condition, Condition::Stopped);
    assert_eq!(ctrl.state.duty, 0);
    ctrl.repeat(config, 4, 60_000, 0);
    assert_eq!(ctrl.condition, Condition::MissingFeedback);
    assert_eq!(ctrl.state.duty, 255);
    ctrl.poll(config, 62_000, 5000);
    assert_eq!(ctrl.state.duty, 125);
    assert_eq!(ctrl.mode(A, 1), Success);
    ctrl.poll(config, 0, 5000);
    assert_eq!(ctrl.state.duty, 125);
    ctrl.poll(config, u32::MAX, 5000);
    assert_eq!(ctrl.state.duty, 255);
    assert!(!ctrl.state.manual && !ctrl.state.controllable);

    // The mailbox clock policy remains throttled at 73 C after reaching 82 C.
    ctrl.poll(config, 82_000, u32::MAX);
    assert_eq!(ctrl.state.duty, 255);
    assert!(!ctrl.state.measured);
    ctrl.poll(config, 73_000, 6000);
    assert_eq!(ctrl.state.duty, 255);
    ctrl.poll(config, 50_000, 5000);
    assert_eq!(ctrl.state.duty, 75);
}

#[test]
fn cold_start_and_unstable_tachometer() {
    check_cold_start(&STOCK);
}

fn check_cold_start(config: &Config) {
    let mut cold = Controller::default();
    cold.poll(config, 0, u32::MAX);
    assert_eq!(cold.state.duty, 255);
    assert!(!cold.state.controllable);
    cold.poll(config, 40_000, 0);
    assert_eq!(cold.state.duty, 0);
    cold.repeat(config, 10, 52_000, 0);
    assert!(!cold.state.controllable);
    assert_eq!(cold.condition, Condition::Unobserved);
    for i in 0..10 {
        cold.poll(config, 52_000, if i % 2 == 1 { 3000 } else { 3900 });
    }
    assert_eq!(cold.range.low.duty, 0);
    cold.poll(config, config.critical, 3500);
    assert_eq!(cold.state.duty, 255);
    assert_eq!(cold.condition, Condition::Emergency);
}

#[test]
fn thermal_override_releases_manual_control() {
    check_thermal_override(&STOCK);
}

fn check_thermal_override(config: &Config) {
    let mut thermal = Controller::default();
    thermal.repeat(config, 5, 50_000, 3000);
    thermal.repeat(config, 5, 68_000, 7500);
    assert_eq!(thermal.mode(A, 1), RequestResult::Success);
    assert_eq!(thermal.target(3000), RequestResult::Success);
    thermal.poll(config, 76_000, 7500);
    assert_eq!(
        (thermal.state.duty, thermal.state.requested_rpm),
        (250, 3000)
    );
    thermal.poll(config, 83_000, 9000);
    assert_eq!(thermal.state.duty, 255);
    assert!(!thermal.state.manual);
    assert_eq!(thermal.owner, 0);
    assert_eq!(thermal.mode(B, 1), RequestResult::Unavailable);
}

#[test]
fn temperature_filter() {
    check_temperature_filter(&STOCK);
}

fn check_temperature_filter(config: &Config) {
    let mut filtered = 0;
    assert_eq!(filter(&mut filtered, 58_000, config.critical), 58_000);
    assert!(filter(&mut filtered, 61_000, config.critical) < 60_000);
    for _ in 0..10 {
        filter(&mut filtered, 61_000, config.critical);
    }
    assert!(filtered >= 60_500);
    assert_eq!(filter(&mut filtered, 76_000, config.critical), 76_000);
    assert_eq!(filter(&mut filtered, 0, config.critical), 0);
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

#[test]
#[ignore = "requires local Pi firmware via tests/drivers/run_fan_tests.sh"]
fn firmware_tree() {
    let path = std::env::var_os("PECTIN_FAN_DTB").expect("firmware tree path");
    let case = std::env::var("PECTIN_FAN_CASE").expect("firmware case");
    let bytes = std::fs::read(path).expect("read firmware tree");
    let mut config = Config::default();
    discover(
        Tree::from_bytes(&bytes).expect("firmware tree size"),
        &mut config,
    );

    let route = match case.as_str() {
        "unknown" => 0,
        "disabled" => DISABLED,
        "external" => OTHER,
        _ => CONNECTOR,
    };
    assert_eq!(config.route, route);
    if route != CONNECTOR {
        return;
    }
    let mut control = Controller::default();
    if case == "invalid" {
        assert!(!config.valid);
        control.poll(&config, 45_000, 0);
        assert_eq!(control.state.duty, 255);
        assert!(!control.state.controllable);
        return;
    }
    assert!(config.valid);
    assert_eq!(config.poll_ms, 1000);
    assert_eq!(config.period_ns, 41_566);
    match case.as_str() {
        "stock" => {
            assert!(config.tach);
            assert_eq!(config.steps, STOCK.steps);
            check_trips(&config);
            check_manual_control(&config);
            check_cold_start(&config);
            check_thermal_override(&config);
            check_temperature_filter(&config);
            pwm_slew_limiter();
            smc_fan_directory();
        }
        "custom" => {
            let mut check = trip_checker(&config);
            check(53_000, 0);
            check(54_000, 90);
            check(51_000, 90);
            check(50_999, 0);
            check(75_000, 255);
        }
        "no-tach" => {
            assert!(!config.tach);
            control.repeat(&config, 10, 62_000, 6000);
            assert!(!control.state.measured && !control.state.controllable);
            assert_eq!(control.state.duty, 125);
        }
        _ => panic!("unexpected firmware case {case}"),
    }
}
