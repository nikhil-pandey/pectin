//! The 12 power button cases from tests/drivers/pwrbtn_host_test.cpp at 0d3b850a.
//! The native register offsets and IOHID field IDs are checked in button_policy.hpp.

use super::{
    Edge, KEYBOARD, Mode, PWR_GPIO_BIT, PinFields, PressStats, Samples, copy_event, line,
    parse_mode,
};
use Edge::{Press, Release};
use std::vec::Vec;

#[test]
fn hw_constants() {
    assert_eq!(PWR_GPIO_BIT, 1 << 20);
    assert!(line(0, PWR_GPIO_BIT).pressed);
    assert!(!line(0x0010_0000, PWR_GPIO_BIT).pressed);
    assert!(line(0xffef_ffff, PWR_GPIO_BIT).pressed);
    assert!(line(0, 0x0010_0000).input);
    assert!(!line(0, 0xffef_ffff).input);
    assert!(!line(u32::MAX, u32::MAX).reachable);
    assert!(line(u32::MAX, 0x0010_0000).reachable);

    let c0 = PinFields {
        mux_off: 0x08,
        mux_shift: 16,
        pull_off: 0x20,
        pull_shift: 24,
    };
    let d0 = PinFields {
        mux_off: 0x04,
        mux_shift: 16,
        pull_off: 0x14,
        pull_shift: 4,
    };
    assert_eq!(c0.decode(0x000a_0000, 0).fsel, 0xa);
    assert_eq!(d0.decode(0, 0x20).pull, 2);
}

#[test]
fn hid_encoding() {
    // AppleVirtualPlatformButtons in 26B131 dispatches Consumer/Power keyboard events.
    assert_eq!(KEYBOARD, 3);
    for down in [true, false] {
        let key = copy_event(3, false, 0, 0, down);
        assert_eq!((key.page, key.usage, key.down), (0x0c, 0x30, down));
    }
    assert!(copy_event(3, false, 0, 0, false).send);
    assert!(copy_event(3, true, 0x0c, 0x30, false).send);
    assert!(!copy_event(3, true, 0x0c, 0xe9, false).send);
    assert!(!copy_event(3, true, 0x07, 0x30, false).send);
    assert!(!copy_event(1, false, 0, 0, false).send);
}

#[test]
fn bootargs() {
    assert_eq!(parse_mode(false, 0), Mode::On);
    assert_eq!(parse_mode(true, 0), Mode::Off);
    assert_eq!(parse_mode(true, 1), Mode::On);
    assert_eq!(parse_mode(true, 2), Mode::Observe);
    assert_eq!(parse_mode(true, 7), Mode::On);

    for (present, value, expected) in [
        (false, 0, 50),
        (true, 3, 10),
        (true, -5, 10),
        (true, 999, 200),
        (true, 80, 80),
    ] {
        let timing = Samples::default().configure(present, value, false, 0);
        assert_eq!(timing.debounce_ms, expected);
    }
}

#[derive(Default)]
struct History {
    edges: Vec<Edge>,
    times_us: Vec<u64>,
    stats: PressStats,
}

// The fixture describes half-open pressed intervals in ms. Feed the work loop
// the bank-zero sample and the level it published on the last edge.
fn sample(pressed: &[(u64, u64)], until_ms: u64, poll_ms: usize, debounce_ms: i32) -> History {
    let mut samples = Samples::default();
    samples.configure(true, debounce_ms, false, 0);
    let mut reported = false;
    let mut history = History::default();
    for now in (1000..=until_ms).step_by(poll_ms) {
        let down = pressed
            .iter()
            .any(|&(start, end)| (start..end).contains(&now));
        let data = if down { 0 } else { PWR_GPIO_BIT };
        let result = samples.poll(&mut history.stats, data, now * 1000, reported, Mode::On);
        if result.edge != Edge::None {
            reported = result.key.down;
            history.edges.push(result.edge);
            history.times_us.push(result.edge_us);
        }
    }
    history
}

fn run(pressed: &[(u64, u64)], until_ms: u64) -> History {
    sample(pressed, until_ms, 20, 50)
}

#[test]
fn clean_short_press() {
    let history = run(&[(2000, 2200)], 4000);
    assert_eq!(history.edges, [Press, Release]);
    // Edges are timestamped at the first sample of the stable run.
    assert_eq!(history.times_us, [2_000_000, 2_200_000]);
}

#[test]
fn bounce_is_filtered() {
    let mut pressed = Vec::new();
    for t in (1990..2010).step_by(4) {
        pressed.push((t, t + 2));
    }
    pressed.push((2010, 2310));
    for t in (2310..2330).step_by(4) {
        pressed.push((t + 1, t + 3));
    }
    // Sample at 1 kHz to see every bounce.
    let history = sample(&pressed, 4000, 1, 50);
    assert_eq!(history.edges, [Press, Release]);
    assert_eq!(history.times_us[0], 2_010_000);
}

#[test]
fn glitch_shorter_than_debounce_ignored() {
    assert!(run(&[(2000, 2040)], 4000).edges.is_empty());
}

#[test]
fn long_hold_single_pair() {
    let history = run(&[(2000, 12_000)], 14_000);
    assert_eq!(history.edges, [Press, Release]);
    assert_eq!(history.stats.presses, 1);
    assert_eq!(history.stats.last_hold_ms, 10_000);
}

#[test]
fn held_at_boot_not_reported() {
    assert!(run(&[(0, 3000)], 5000).edges.is_empty());
    let history = run(&[(0, 3000), (6000, 6500)], 8000);
    assert_eq!(history.edges.len(), 2);
    assert_eq!(history.times_us[0], 6_000_000);
}

#[test]
fn stuck_low_never_arms() {
    assert!(run(&[(0, 100_000)], 99_000).edges.is_empty());
}

#[test]
fn double_press() {
    let history = run(&[(2000, 2150), (2300, 2450)], 4000);
    assert_eq!(history.edges, [Press, Release, Press, Release]);
}

#[test]
fn poll_and_debounce_ranges() {
    // A press of debounce + 2 * poll must be reported once at every phase.
    for poll in 5..=25 {
        let length = 50 + 2 * poll;
        for phase in 0..poll {
            let start = 2000 + phase;
            let history = sample(&[(start, start + length)], 4000, poll as usize, 50);
            assert_eq!(history.edges, [Press, Release]);
        }
    }
    for debounce in (10..=200).step_by(10) {
        let history = sample(&[(2000, 2600), (3000, 3700)], 6000, 5, debounce);
        assert_eq!(history.edges, [Press, Release, Press, Release]);
    }
}

#[test]
fn loginwindow_windows() {
    // Preserve the 0.5 s tap and 1.6 s hold across the 0.35 s and 1.5 s thresholds.
    for hold in [500, 1600] {
        let history = run(&[(2000, 2000 + hold)], 6000);
        assert_eq!(history.edges.len(), 2);
        assert_eq!(history.times_us[1] - history.times_us[0], hold * 1000);
    }
}
