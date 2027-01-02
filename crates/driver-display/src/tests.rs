//! Display fixtures from tests/drivers.

mod ddc;
mod edid;
mod hotplug;
mod kms;

use crate::hotplug::{Identity, candidates, frame_ticks};
use crate::modes::{Mode, Plane, Settings, disjoint, firmware_scanout};

#[test]
fn monitor_identity() {
    let identity = |serial| {
        let header = [
            0, 255, 255, 255, 255, 255, 255, 0, 0x30, 0xe4, 1, 0, serial, 0, 0, 0, 10, 34,
        ];
        Identity::read(Some(&header), 0)
    };
    let none = Identity::default();
    assert!(identity(2) == identity(2));
    assert!(identity(2) != identity(3));
    assert!(none == Identity::default());
    assert!(identity(2) != none);
}

#[test]
fn modes() {
    let none = Mode::default();
    let hd = Mode::new(1920, 1080);
    let xga = Mode::new(1024, 768);
    let mut out = [none; 4];
    assert_eq!(candidates(none, hd, &mut out), 2);
    assert_eq!([out[0].width, out[1].width], [1920, 1024]);
    assert_eq!(
        candidates(Mode::new(1280, 720), Mode::new(2560, 1440), &mut out),
        4
    );
    assert_eq!(out.map(|m| m.width), [1280, 2560, 1920, 1024]);
    assert_eq!(candidates(none, Mode::new(5120, 2880), &mut out), 2);
    assert_eq!(out[0].width, 1920);
    assert_eq!(candidates(none, none, &mut out), 2);
    assert_eq!(candidates(xga, xga, &mut out), 2);
    assert_eq!([out[0].width, out[1].width], [1024, 1920]);
}

#[test]
fn firmware_scanouts() {
    use crate::modes::reconnect::needs_scanout;

    let page = 16_384;
    let mode = Mode::new(1920, 1080);
    // Framebuffer reuse cases from hotplug_host_test.cpp::test_modes.
    assert!(needs_scanout(false, mode, mode));
    assert!(!needs_scanout(true, mode, mode));
    assert!(needs_scanout(true, Mode::new(1024, 768), mode));
    let settings = Settings {
        mode,
        depth: 32,
        pitch: 7680,
        virtual_size: mode,
    };
    let hdmi0 = Plane {
        address: 0x3f40_0000,
        mode,
        pitch: 0,
    };
    let hdmi1 = Plane {
        address: 0x3ec0_0000,
        mode,
        pitch: 7680,
    };
    let first = firmware_scanout(&settings, &hdmi0, page).unwrap();
    let second = firmware_scanout(&settings, &hdmi1, page).unwrap();
    assert_eq!(first.physical, hdmi0.address);
    assert_eq!(first.stride, 7680);
    assert_eq!(first.size, 8_294_400);
    assert_eq!(second.physical, hdmi1.address);
    assert_ne!(second.size, 0);
    assert!(disjoint(
        first.physical,
        first.size,
        second.physical,
        second.size,
        page
    ));
    assert!(!disjoint(
        first.physical,
        first.size,
        first.physical,
        first.size,
        page
    ));

    // native_display_swap in display_firmware_scanout.hpp at e004004e
    // was used only by the fixture. Preserve the TFU rectangle cases here.
    let native =
        |fb: &crate::scanout::direct::Framebuffer, source: [u32; 4], destination: [u32; 4]| {
            let output = [0, 0, fb.width, fb.height];
            source == output && destination == output
        };
    let full = [0, 0, 1920, 1080];
    assert!(native(&first, full, full));
    assert!(native(&second, full, full));
    assert!(!native(&second, [1, 0, 1920, 1080], full));
    assert!(!native(&second, full, [0, 0, 1280, 720]));

    for bad in [
        Plane {
            pitch: 4096,
            ..hdmi1
        },
        Plane {
            address: 0x3fff_0000,
            ..hdmi1
        },
        Plane {
            mode: Mode::new(640, 1080),
            ..hdmi1
        },
    ] {
        assert!(firmware_scanout(&settings, &bad, page).is_none());
    }
    let overlapping = first.physical + u64::from(page);
    assert!(!disjoint(
        first.physical,
        first.size,
        overlapping,
        second.size,
        page
    ));
}

#[test]
fn frame_period() {
    assert_eq!(frame_ticks(54_000_000, 144_000, 60_000), 375_000);
    assert_eq!(frame_ticks(54_000_000, 0, 60_000), 900_000);
    assert_eq!(frame_ticks(54_000_000, 0, 0), 900_000);
}

// The identity consumes the first 18 bytes of make_head in hotplug_host_test.cpp.
fn head(product: u16, serial: u32) -> [u8; 18] {
    let mut bytes = [
        0, 255, 255, 255, 255, 255, 255, 0, 0x30, 0xe4, 0, 0, 0, 0, 0, 0, 10, 34,
    ];
    bytes[10..12].copy_from_slice(&product.to_le_bytes());
    bytes[12..16].copy_from_slice(&serial.to_le_bytes());
    bytes
}

#[test]
fn edid_id() {
    let mut bytes = head(0x1234, 7);
    let id = Identity::read(Some(&bytes), 0);
    assert!(id.valid);
    assert_eq!(id.bytes[0], 0x30);
    assert_eq!(&id.bytes[2..5], &[0x34, 0x12, 7]);
    bytes[0] = 1;
    assert!(!Identity::read(Some(&bytes), 0).valid);
    assert!(!Identity::read(None, 0).valid);

    let id_of = |serial| Identity::read(Some(&head(1, serial)), 0);
    assert!(id_of(2) == id_of(2));
    assert!(id_of(2) != id_of(3));
    assert!(Identity::default() == Identity::default());
    assert!(id_of(2) != Identity::default());

    // The add-on timing from test_stand_in in hotplug_host_test.cpp.
    let mut addon = [0; 128];
    addon[..18].copy_from_slice(&head(0x5b11, 7));
    addon[54..62].copy_from_slice(&[0x56, 0x5e, 0x00, 0xa0, 0xa0, 0xa0, 0x29, 0x50]);
    let size = crate::hotplug::watch::desktop_size(&addon);
    assert_eq!(size.width, 2560);
    assert_eq!(size.height, 1440);
}
