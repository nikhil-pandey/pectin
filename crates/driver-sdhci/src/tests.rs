//! Cases from tests/drivers/sdhci_host_test.cpp.
#![forbid(unsafe_code)]

use crate::bus;

// Counter and speed-step checks from the native step_down fixture.
#[test]
fn step_down() {
    let mut health = bus::Health::default();
    for _ in 0..3 {
        health = health.record(false);
    }
    assert!(!health.too_fast());
    health = health.record(false);
    assert!(health.too_fast());

    health = bus::Health::default();
    for _ in 0..96 {
        health = health.record(true);
    }
    for _ in 0..4 {
        health = health.record(false);
    }
    assert!(health.commands == 100 && health.too_fast());
    for _ in 0..60 {
        health = health.record(true);
    }
    assert!(health.commands == 160 && health.failures == 4 && !health.too_fast());
    health = health.record(false).record(false);
    assert!(health.failures == 6 && !health.too_fast());
    for _ in 0..6 {
        health = health.record(false);
    }
    assert!(health.failures > health.commands / 16 && health.too_fast());

    assert_eq!(bus::slower(200), 100);
    assert_eq!(bus::slower(100), 50);
    assert_eq!(bus::slower(50), 25);
    assert_eq!(bus::slower(25), 0);
    assert_eq!(bus::slower(0), 0);
}

#[test]
fn current_limits() {
    for current in 0..=u8::MAX {
        let expected = if current & 8 != 0 {
            3
        } else if current & 4 != 0 {
            2
        } else if current & 2 != 0 {
            1
        } else {
            0
        };
        assert_eq!(bus::limit(current), expected, "CMD6 group 4 {current:#04x}");
    }
}
