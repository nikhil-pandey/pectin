//! Monitor and firmware cases from tests/drivers/hotplug_host_test.cpp.
#![forbid(unsafe_code)]

use super::head;
use crate::hotplug::{Event, Identity, Monitor, State, connected_at_boot, port_for_display_id};

fn identity(product: u16, serial: u32, port: u32) -> Identity {
    Identity::read(Some(&head(product, serial)), port)
}

fn boot(scanout: bool, read: Option<Identity>) -> Monitor {
    let mut m = Monitor {
        state: State::Absent,
        ddc_seen: false,
        id: Identity::default(),
        pending: Identity::default(),
        ok_streak: 0,
        fail_streak: 0,
        since_retry_ms: 0,
    };
    m.boot(scanout, read.is_some(), read.unwrap_or_default(), false);
    m
}

fn interval(m: &Monitor) -> u32 {
    m.schedule(None, false, 0, false).interval_ms
}

fn probe(m: &mut Monitor, answer: Option<Identity>) -> Event {
    m.probe(answer.is_some(), answer.unwrap_or_default(), interval(m))
}

#[test]
fn boot_display_id() {
    assert_eq!(port_for_display_id(2), 0);
    assert_eq!(port_for_display_id(7), 1);
    assert!(port_for_display_id(0) < 0);
    assert!(port_for_display_id(1) < 0);
}

#[test]
fn headless_boot_then_monitor() {
    assert!(!connected_at_boot(false, 1));
    assert!(connected_at_boot(false, 0));
    assert!(connected_at_boot(false, 2));
    let mut m = boot(false, None);
    assert_eq!(m.state, State::Absent);
    assert_eq!(interval(&m), 1_000);
    assert_eq!(probe(&mut m, None), Event::None);
    assert_eq!(probe(&mut m, None), Event::None);
    let kvm = identity(0x6911, 1, 0);
    assert_eq!(probe(&mut m, Some(kvm)), Event::None);
    assert_eq!(probe(&mut m, Some(kvm)), Event::Connect);
    m.report(State::Connected, kvm);
    assert_eq!(m.state, State::Connected);
    assert!(m.ddc_seen);
    assert_eq!(interval(&m), 2_000);
    assert_eq!(probe(&mut m, Some(kvm)), Event::None);
    assert_eq!(probe(&mut m, Some(kvm)), Event::None);
}

#[test]
fn single_answer_is_ignored() {
    let mut m = boot(false, None);
    let kvm = identity(0x6911, 1, 0);
    assert_eq!(probe(&mut m, Some(kvm)), Event::None);
    assert_eq!(probe(&mut m, None), Event::None);
    assert_eq!(probe(&mut m, Some(kvm)), Event::None);
    assert_eq!(probe(&mut m, Some(kvm)), Event::Connect);
}

#[test]
fn alternating_ids_do_not_confirm() {
    let mut m = boot(false, None);
    let a = identity(1, 1, 0);
    let b = identity(2, 2, 0);
    assert_eq!(probe(&mut m, Some(a)), Event::None);
    assert_eq!(probe(&mut m, Some(b)), Event::None);
    assert_eq!(probe(&mut m, Some(a)), Event::None);
    assert_eq!(probe(&mut m, Some(a)), Event::Connect);
}

#[test]
fn unplug_and_replug() {
    let kvm = identity(0x6911, 1, 0);
    let mut m = boot(true, Some(kvm));
    assert_eq!(m.state, State::Connected);
    assert!(m.ddc_seen);
    assert_eq!(probe(&mut m, Some(kvm)), Event::None);
    assert_eq!(probe(&mut m, None), Event::None);
    assert_eq!(probe(&mut m, Some(kvm)), Event::None);
    assert_eq!(probe(&mut m, None), Event::None);
    assert_eq!(probe(&mut m, None), Event::None);
    assert_eq!(probe(&mut m, None), Event::Disconnect);
    assert_eq!(m.state, State::Absent);
    assert!(!m.ddc_seen);
    assert_eq!(probe(&mut m, None), Event::None);
    assert_eq!(probe(&mut m, Some(kvm)), Event::None);
    assert_eq!(probe(&mut m, Some(kvm)), Event::Connect);
    m.report(State::Connected, kvm);
    assert_eq!(m.state, State::Connected);
}

#[test]
fn firmware_display_without_ddc() {
    assert!(connected_at_boot(true, 1));
    let mut m = boot(true, None);
    assert_eq!(m.state, State::Connected);
    assert!(!m.ddc_seen);
    for _ in 0..10 {
        assert_eq!(probe(&mut m, None), Event::None);
    }
    assert_eq!(m.state, State::Connected);
    let mon = identity(0x5a5a, 9, 0);
    assert_eq!(probe(&mut m, Some(mon)), Event::None);
    assert_eq!(probe(&mut m, Some(mon)), Event::Changed);
    assert_eq!(probe(&mut m, Some(mon)), Event::None);
    m.report(State::Connected, mon);
    assert_eq!(probe(&mut m, None), Event::None);
    assert_eq!(probe(&mut m, None), Event::None);
    assert_eq!(probe(&mut m, None), Event::Disconnect);
}

#[test]
fn failed_first_edid() {
    let awaiting_read = |m: &Monitor| m.schedule(None, false, 0, true).count == 1;
    for port in 0..2 {
        let mon = identity(123, 456, port);
        let replacement = identity(123, 457, port);
        let mut m = boot(true, None);
        for _ in 0..3 {
            assert!(awaiting_read(&m));
            assert_eq!(probe(&mut m, Some(mon)), Event::None);
            assert_eq!(probe(&mut m, Some(mon)), Event::Changed);
            m.first_edid_failed();
            assert_eq!(m.state, State::Connected);
            assert!(m.ddc_seen);
        }
        assert_eq!(probe(&mut m, None), Event::None);
        assert_eq!(probe(&mut m, Some(mon)), Event::None);
        assert_eq!(probe(&mut m, Some(replacement)), Event::None);
        assert_eq!(probe(&mut m, Some(replacement)), Event::Changed);
        m.report(State::Connected, replacement);
        assert!(!awaiting_read(&m));
        assert_eq!(probe(&mut m, Some(replacement)), Event::None);

        m.boot(true, false, Identity::default(), false);
        assert_eq!(probe(&mut m, Some(mon)), Event::None);
        assert_eq!(probe(&mut m, Some(mon)), Event::Changed);
        m.first_edid_failed();
        assert_eq!(probe(&mut m, None), Event::None);
        assert_eq!(probe(&mut m, None), Event::None);
        assert_eq!(probe(&mut m, None), Event::Disconnect);
        assert!(!awaiting_read(&m));
        let other = identity(123, 456, port ^ 1);
        assert_eq!(probe(&mut m, Some(other)), Event::None);
        assert_eq!(probe(&mut m, Some(other)), Event::Connect);
    }
}

#[test]
fn monitor_swap() {
    let a = identity(1, 1, 0);
    let b = identity(2, 2, 0);
    let mut m = boot(true, Some(a));
    assert_eq!(probe(&mut m, Some(b)), Event::None);
    assert_eq!(probe(&mut m, Some(b)), Event::Changed);
    assert_eq!(probe(&mut m, Some(b)), Event::None);
    m.report(State::Connected, b);
    assert_eq!(probe(&mut m, Some(b)), Event::None);
}

#[test]
fn monitor_port_change() {
    let hdmi0 = identity(1, 1, 0);
    let hdmi1 = identity(1, 1, 1);
    let mut m = boot(true, Some(hdmi0));
    assert_eq!(probe(&mut m, Some(hdmi1)), Event::None);
    assert_eq!(probe(&mut m, Some(hdmi1)), Event::Changed);
    m.report(State::Connected, hdmi1);
    assert_eq!(probe(&mut m, Some(hdmi1)), Event::None);
}

#[test]
fn stand_in() {
    let stand_in = |m: &Monitor| m.schedule(None, false, 0, false).stand_in;
    let card = identity(0x5b11, 7, 2);
    let here = identity(0x5b11, 7, 0);
    let mut m = boot(false, None);
    assert!(!stand_in(&m));
    assert_eq!(probe(&mut m, Some(card)), Event::None);
    assert_eq!(probe(&mut m, Some(card)), Event::Connect);
    m.report(State::Connected, card);
    assert!(stand_in(&m));
    assert_eq!(probe(&mut m, Some(card)), Event::None);
    let resized = identity(0x5b11, 8, 2);
    assert_eq!(probe(&mut m, Some(resized)), Event::None);
    assert_eq!(probe(&mut m, Some(resized)), Event::Changed);
    m.report(State::Connected, card);
    assert_eq!(probe(&mut m, Some(here)), Event::None);
    assert_eq!(probe(&mut m, Some(here)), Event::Changed);
    m.report(State::Connected, here);
    assert!(!stand_in(&m));
    assert_eq!(probe(&mut m, Some(card)), Event::None);
    assert_eq!(probe(&mut m, Some(here)), Event::None);
    assert!(!stand_in(&m));
    m.report(State::Connected, card);
    for _ in 1..3 {
        let _ = probe(&mut m, None);
    }
    assert_eq!(probe(&mut m, None), Event::Disconnect);
    assert!(!stand_in(&m));
}

#[test]
fn no_scanout_retry() {
    let a = identity(1, 1, 0);
    let mut m = boot(false, None);
    let _ = probe(&mut m, Some(a));
    assert_eq!(probe(&mut m, Some(a)), Event::Connect);
    m.report(State::NoScanout, a);
    assert_eq!(m.state, State::NoScanout);
    assert_eq!(interval(&m), 1_000);
    let (mut retries, mut none) = (0, 0);
    for _ in 0..10 {
        match probe(&mut m, Some(a)) {
            Event::Retry => retries += 1,
            Event::None => none += 1,
            _ => {}
        }
    }
    assert_eq!((retries, none), (2, 8));
    let b = identity(2, 2, 0);
    let _ = probe(&mut m, Some(b));
    assert_eq!(probe(&mut m, Some(b)), Event::Connect);
    m.report(State::NoScanout, b);
    for _ in 0..3 {
        assert_eq!(probe(&mut m, None), Event::None);
    }
    assert_eq!(m.state, State::Absent);
}

#[test]
fn boot_edid_but_no_fb() {
    let a = identity(1, 1, 0);
    let mut m = boot(false, Some(a));
    let mut retries = 0;
    assert_eq!(m.state, State::NoScanout);
    for _ in 0..5 {
        if probe(&mut m, Some(a)) == Event::Retry {
            retries += 1;
        }
    }
    assert_eq!(retries, 1);
}
