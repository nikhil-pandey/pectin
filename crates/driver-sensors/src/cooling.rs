//! Resolve the Pi 5 / CM5 cooling connector and the four firmware thermal trips.
#![forbid(unsafe_code)]

use crate::fan::Config;
use core::ffi::CStr;
use pectin_platform_firmware::{Properties, Tree};

pub(crate) const DISABLED: u8 = 1;
pub(crate) const OTHER: u8 = 2;
pub(crate) const CONNECTOR: u8 = 3;

const FAN: &CStr = c"/cooling_fan";
const PWM: &CStr = c"/axi/pcie@1000120000/rp1/pwm@9c000";
const PIN: &CStr = c"/axi/pcie@1000120000/rp1/gpio@d0000/rp1_pwm1_gpio45";
const CLOCKS: &CStr = c"/axi/pcie@1000120000/rp1/clocks@18000";
const ZONE: &CStr = c"/thermal-zones/cpu-thermal";
const CRITICAL: &CStr = c"/thermal-zones/cpu-thermal/trips/cpu-crit";
const TRIPS: [(&CStr, &CStr); 4] = [
    (
        c"/thermal-zones/cpu-thermal/trips/cpu-tepid",
        c"/thermal-zones/cpu-thermal/cooling-maps/tepid",
    ),
    (
        c"/thermal-zones/cpu-thermal/trips/cpu-warm",
        c"/thermal-zones/cpu-thermal/cooling-maps/warm",
    ),
    (
        c"/thermal-zones/cpu-thermal/trips/cpu-hot",
        c"/thermal-zones/cpu-thermal/cooling-maps/hot",
    ),
    (
        c"/thermal-zones/cpu-thermal/trips/cpu-vhot",
        c"/thermal-zones/cpu-thermal/cooling-maps/vhot",
    ),
];

fn number(tree: &Tree<'_>, node: &CStr, property: &CStr) -> u32 {
    match tree.get(node, property) {
        Some([a, b, c, d]) => u32::from_be_bytes([*a, *b, *c, *d]),
        _ => u32::MAX,
    }
}

// Keep partial results on rejection. In particular a recognized connector with
// an invalid thermal curve still needs the driver's full-cooling path.
pub(crate) fn discover(tree: Tree<'_>, config: &mut Config) {
    if tree.get(FAN, c"compatible").is_none() {
        return;
    }
    if !tree.enabled(FAN) {
        if tree.text(FAN, c"status", b"disabled\0") {
            config.route = DISABLED;
        }
        return;
    }

    config.route = OTHER;
    let controller = tree.ph(PWM);
    let mux = tree.ph(PIN);
    let clock = tree.ph(CLOCKS);
    if controller == 0
        || mux == 0
        || clock == 0
        || !tree.enabled(PWM)
        || !tree.enabled(PIN)
        || !tree.enabled(CLOCKS)
        || !tree.enabled(c"/axi/pcie@1000120000/rp1")
        || !tree.enabled(c"/axi/pcie@1000120000")
        || !tree.enabled(c"/axi/pcie@1000120000/rp1/gpio@d0000")
        || !tree.text(FAN, c"compatible", b"pwm-fan\0")
        || !tree.text(PWM, c"compatible", b"raspberrypi,rp1-pwm\0")
        || !tree.cells(PWM, c"reg", &[0xc0, 0x4009_c000, 0, 256])
        || !tree.cells(PWM, c"#pwm-cells", &[3])
        || !tree.cells(PWM, c"pinctrl-0", &[mux])
        || !tree.text(PIN, c"pins", b"gpio45\0")
        || !tree.text(PIN, c"function", b"pwm1\0")
        || !tree.cells(PWM, c"clocks", &[clock, 18])
        || !tree.cells(PWM, c"assigned-clock-rates", &[50_000_000])
        || !tree.cells(FAN, c"pwms", &[controller, 3, 41_566, 1])
    {
        return;
    }
    config.route = CONNECTOR;
    // The complete PWM specifier above includes this exact period in ns.
    config.period_ns = 41_566;
    config.tach = tree.cells(FAN, c"rpm-regmap", &[controller])
        && tree.cells(FAN, c"rpm-offset", &[0x3c])
        && tree.get(FAN, c"interrupts").is_none()
        && tree.get(FAN, c"interrupts-extended").is_none();
    let id = tree.ph(FAN);
    let Some(levels) = tree.get(FAN, c"cooling-levels") else {
        return;
    };
    let ([first, levels @ ..], []) = levels.as_chunks::<4>() else {
        return;
    };
    if id == 0
        || !tree.enabled(ZONE)
        || !tree.cells(FAN, c"#cooling-cells", &[2])
        || levels.len() != 4
        || u32::from_be_bytes(*first) != 0
    {
        return;
    }
    config.poll_ms = number(&tree, ZONE, c"polling-delay");
    config.critical = number(&tree, CRITICAL, c"temperature");
    if config.poll_ms != 1000
        || !(1..=125_000).contains(&config.critical)
        || !tree.text(CRITICAL, c"type", b"critical\0")
    {
        return;
    }

    let mut previous_temp = 0;
    let mut previous_level = 0;
    for (i, ((trip, map), (level, step))) in TRIPS
        .iter()
        .zip(levels.iter().zip(&mut config.steps))
        .enumerate()
    {
        let handle = tree.ph(trip);
        let state = i as u32 + 1;
        if handle == 0
            || !tree.enabled(trip)
            || !tree.enabled(map)
            || !tree.text(trip, c"type", b"active\0")
            || !tree.cells(map, c"trip", &[handle])
            || !tree.cells(map, c"cooling-device", &[id, state, state])
        {
            return;
        }
        step.enter = number(&tree, trip, c"temperature");
        step.hysteresis = number(&tree, trip, c"hysteresis");
        step.level = u32::from_be_bytes(*level);
        if step.enter >= config.critical
            || step.hysteresis > step.enter
            || step.level > 255
            || step.enter < previous_temp
            || step.level < previous_level
        {
            return;
        }
        previous_temp = step.enter;
        previous_level = step.level;
    }
    config.valid = true;
}
