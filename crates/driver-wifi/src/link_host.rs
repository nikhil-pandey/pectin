//! Hosted ControlLink scenarios from tests/wifi/test_wifi_link.cpp.
//! Both profiles exercise the native class against the same timed radio.

mod firmware;
#[cfg(native_wifi_cpp)]
pub(crate) mod frames;
pub(crate) mod native;
pub(crate) mod radio;
#[cfg(native_wifi_cpp)]
pub(crate) mod reference;

use firmware::{ALL_CHANNELS, Firmware};
use native::{BACKGROUND, BEST_EFFORT, BLOCKED, Link, SENT, VIDEO, VOICE, header};
use std::vec::Vec;

const SSID: [u8; 3] = *b"Pi5";
const BSSID: [u8; 6] = [2, 0x7a, 0xa4, 0x93, 0xcd, 0xe0];
const CHANNEL_100: u16 = 0xd064;

fn setup(configure: impl FnOnce(&mut Firmware)) -> Link {
    radio::with(|firmware| {
        *firmware = Firmware::default();
        configure(firmware);
    });
    let link = Link::allocate();
    radio::renew();
    link
}

struct Result {
    joined: bool,
    transport_alive: bool,
    scans: Vec<u32>,
    joins: u32,
}

fn join(visible_from_scan: usize, channel_us: u64, candidates: u16) -> Result {
    let link = setup(|radio| {
        radio.visible_from_scan = visible_from_scan;
        radio.channel_us = channel_us;
    });
    let channels: Vec<_> = (0..candidates).map(|i| CHANNEL_100 + 4 * i).collect();
    let joined = link.candidates(&channels);
    let transport_alive = link.service();
    radio::with(|radio| Result {
        joined,
        transport_alive,
        scans: radio.scans.clone(),
        joins: radio.joins,
    })
}

fn test_join_scans() {
    let first = join(1, 110_000, 1);
    assert!(first.joined && first.transport_alive && first.joins == 1 && first.scans == [1]);
    let second = join(2, 110_000, 1);
    assert!(second.joined && second.scans == [1, 1]);
    let full = join(3, 110_000, 1);
    assert!(full.joined && full.scans == [1, 1, ALL_CHANNELS]);
}

fn test_missing_network_keeps_transport() {
    for channel_us in [80_000, 110_000, 160_000, 250_000] {
        for candidates in [0, 1, 10] {
            let result = join(0, channel_us, candidates);
            assert!(!result.joined && result.joins == 0 && result.transport_alive);
            assert_eq!(
                result.scans.iter().filter(|&&n| n == ALL_CHANNELS).count(),
                1
            );
        }
    }
}

fn test_hidden_network() {
    let joins = |name: &[u8], preferred| {
        let link = setup(|radio| {
            radio.visible_from_scan = 1;
            radio.name = name.to_vec();
        });
        link.hidden(preferred)
    };
    assert!(joins(&[], Some(true)) && joins(&[0, 0, 0], Some(true)));
    assert!(!joins(&[], Some(false)) && !joins(&[], None) && !joins(b"Pi4", Some(true)));
}

fn test_halt_seen_by_command() {
    let link = setup(|_| {});
    assert!(link.service());
    radio::with(|radio| radio.halt_report = true);
    assert!(!link.read_noise() && !radio::with(|radio| radio.halt_report));
    assert!(!link.service());
}

fn test_data_during_scan() {
    let link = setup(|radio| radio.visible_from_scan = 1);
    link.connect(200);
    let traffic = &link.traffic;
    assert_eq!(traffic.sent.get(), 0);
    assert!(link.start());
    let start = radio::now();
    assert!(link.scan());
    let (frames, channel_us) = radio::with(|radio| (radio.data_frames, radio.channel_us));
    assert!(traffic.queued.get() == 0 && frames == 200 && traffic.received.get() == 200);
    let scan_us = u64::from(ALL_CHANNELS) * channel_us;
    assert!(traffic.last_sent_us.get() - start < scan_us / 10 && radio::now() - start >= scan_us);
}

fn test_scans_share_one_interrupt() {
    radio::with(|radio| {
        *radio = Firmware::default();
        radio.channel_us = 1000;
    });
    let link = Link::allocate();
    radio::reset_registrations();
    assert!(link.start());
    let scans = 2 * radio::INTERRUPT_SLOTS;
    for _ in 0..scans {
        assert!(link.scan());
    }
    assert_eq!(radio::with(|radio| radio.scans.len()), scans as usize);
    assert_eq!(radio::registrations(), 1);
}

fn test_priority_flow_control() {
    let link = setup(|radio| radio.visible_from_scan = 1);
    link.connect(0);
    let frame = [0; 100];
    assert!(
        link.send(&frame, BEST_EFFORT) == SENT && radio::with(|radio| radio.last_priority) == 0
    );
    assert_eq!(link.send(&frame, VIDEO), SENT);
    assert_eq!(radio::with(|radio| radio.last_priority), 5);
    radio::with(|radio| radio.flow = 1 << 2);
    link.read_rssi();
    assert_eq!(link.send(&frame, BEST_EFFORT), BLOCKED);
    assert!(link.blocked(BEST_EFFORT) && !link.blocked(BACKGROUND));
    assert_eq!(link.send(&frame, VOICE), SENT);
    assert_eq!(radio::with(|radio| radio.last_priority), 6);
}

// SAFETY: The fixture archive alone defines the hosted executable entry.
#[allow(unsafe_code, reason = "standalone native test entry point")]
#[unsafe(no_mangle)]
extern "C" fn main() -> i32 {
    test_join_scans();
    test_missing_network_keeps_transport();
    test_hidden_network();
    test_data_during_scan();
    test_scans_share_one_interrupt();
    test_priority_flow_control();
    test_halt_seen_by_command();
    std::println!("native Wi-Fi link tests passed");
    0
}
