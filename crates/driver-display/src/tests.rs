//! Display fixtures from tests/drivers, including raw DisplayID descriptors.
use crate::hotplug::{Identity, candidates, frame_ticks};
use crate::link::{Axis, Request, Storage, raster};
use crate::modes::{Mode, Plane, Settings, disjoint, firmware_size};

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
    let first = firmware_size(&settings, &hdmi0, page);
    let second = firmware_size(&settings, &hdmi1, page);
    assert_eq!(first, 8_294_400);
    assert_ne!(second, 0);
    assert!(disjoint(hdmi0.address, first, hdmi1.address, second, page));
    assert!(!disjoint(hdmi0.address, first, hdmi0.address, first, page));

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
        assert_eq!(firmware_size(&settings, &bad, page), 0);
    }
    let overlapping = hdmi0.address + u64::from(page);
    assert!(!disjoint(hdmi0.address, first, overlapping, second, page));
}

#[test]
fn frame_period() {
    assert_eq!(frame_ticks(54_000_000, 144_000, 60_000), 375_000);
    assert_eq!(frame_ticks(54_000_000, 0, 60_000), 900_000);
    assert_eq!(frame_ticks(54_000_000, 0, 0), 900_000);
}

// Mode requests from tests/drivers/hdmi_kms_notify_test.cpp. The native
// workload also checks register writes, locking and notification order.
const HD: Request = Request {
    h: Axis {
        active: 1920,
        blanking: 280,
        front: 88,
        sync: 44,
    },
    v: Axis {
        active: 1080,
        blanking: 45,
        front: 4,
        sync: 5,
    },
    hpositive: true,
    vpositive: true,
    hz: 148_500_000,
};
const ADDRESS: u64 = 0x1_0000_0000;

#[test]
fn mode_timing() {
    for horizontal in [false, true] {
        let accepts = |axis| {
            let mut request = HD;
            if horizontal {
                request.h = axis;
            } else {
                request.v = axis;
            }
            raster(&request, ADDRESS, 7680).is_some()
        };
        let mut edge = if horizontal { HD.h } else { HD.v };
        assert!(!accepts(Axis { active: 0, ..edge }));
        assert!(!accepts(Axis {
            blanking: 0,
            ..edge
        }));
        assert!(!accepts(Axis { sync: 0, ..edge }));
        edge.blanking = edge.front + edge.sync;
        assert!(!accepts(edge));
        edge.blanking += 1;
        assert!(accepts(edge));
        edge.front = 0;
        assert!(accepts(edge));
        edge.front = u16::MAX;
        assert!(!accepts(edge));
    }
    for hz in [24_999_999, 600_000_001] {
        assert!(raster(&Request { hz, ..HD }, ADDRESS, 7680).is_none());
    }
    let mut beyond = HD;
    beyond.v.sync = 32;
    beyond.v.blanking = 33 + beyond.v.front;
    assert!(raster(&beyond, ADDRESS, 7680).is_none());
    beyond = HD;
    beyond.v.blanking = 512 + beyond.v.sync + beyond.v.front;
    assert!(raster(&beyond, ADDRESS, 7680).is_none());
}

#[test]
fn mode_storage() {
    let top = 1 << 40;
    let end_aligned = top - 7680 * u64::from(HD.v.active);
    let fits = |address, stride, slot| {
        let storage = Storage {
            address,
            stride,
            slot,
            height: HD.v.active,
        };
        storage.fits() && raster(&HD, address, stride).is_some()
    };
    for address in [top, end_aligned + 1, u64::MAX, 0] {
        assert!(!fits(address, 7680, 0x600));
    }
    assert!(!fits(ADDRESS, 1 << 17, 0x600));
    assert!(!fits(ADDRESS, 7680, 4087));
    assert!(!fits(ADDRESS, 7680, 4095));
    assert!(fits(end_aligned, 7680, 4086));
    assert!(!fits(ADDRESS, 7679, 0x600));
    assert!(fits(ADDRESS, 7680, 0x600));
}

#[test]
fn edid_id() {
    use crate::hotplug::Identity;

    // The identity consumes the first 18 bytes of make_head in hotplug_host_test.cpp.
    let head = |product: u16, serial: u32| {
        let mut bytes = [
            0, 255, 255, 255, 255, 255, 255, 0, 0x30, 0xe4, 0, 0, 0, 0, 0, 0, 10, 34,
        ];
        bytes[10..12].copy_from_slice(&product.to_le_bytes());
        bytes[12..16].copy_from_slice(&serial.to_le_bytes());
        bytes
    };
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

    display_id();
}

// display_id() in edid_extension_test.cpp checks raw timings. The mailbox
// uses the preferred bit to infer a missing panel size, then drops the bit.
fn display_id() {
    use crate::edid::{self, Descriptor, ExtensionTiming};
    use std::vec::Vec;

    fn read(version: u8, sections: &[(u8, &[u8])]) -> ((u16, u16), Vec<ExtensionTiming>) {
        let mut block = [0; 128];
        block[..2].copy_from_slice(&[0x70, version]);
        let mut at = 5;
        for &(tag, bytes) in sections {
            block[at] = tag;
            block[at + 2] = bytes.len() as u8;
            at += 3;
            block[at..at + bytes.len()].copy_from_slice(bytes);
            at += bytes.len();
        }
        block[2] = (at - 5) as u8;
        let mut native = (0, 0);
        let mut timings = Vec::new();
        edid::display_id(&block, |entry| match entry {
            Descriptor::Native(size) => native = (size.width, size.height),
            Descriptor::Timing(timing) => timings.push(timing),
        });
        (native, timings)
    }

    let timing = |clock: u32, options| {
        let [a, b, c, _] = (clock - 1).to_le_bytes();
        [
            a, b, c, options, 0x6f, 0x0d, 0x9f, 0, 0x2f, 0x80, 0x1f, 0, 0x9f, 5, 0x28, 0, 2, 0, 9,
            0,
        ]
    };
    let size = [0x4a, 0x24, 0x50, 0x0f, 0, 0x14, 0x70, 8, 0, 0, 0, 0];
    for (version, clock, size_tag, tag, other) in
        [(0x13, 31975, 1, 3, 0x22), (0x20, 319750, 0x21, 0x22, 3)]
    {
        let descriptor = timing(clock, 0x80);
        let (native, timings) = read(
            version,
            &[
                (size_tag, &size),
                (0x7f, &[1, 2, 3]),
                (tag, &descriptor),
                (other, &descriptor),
            ],
        );
        assert_eq!(native, (5120, 2160));
        assert_eq!(timings.len(), 1);
        let t = &timings[0];
        assert!(t.clock_khz == 319750 && t.preferred && t.h_positive && !t.v_positive);
        assert_eq!(
            (t.width, t.h_blank, t.h_front, t.h_sync),
            (3440, 160, 48, 32)
        );
        assert_eq!(
            (t.height, t.v_blank, t.v_front, t.v_sync),
            (1440, 41, 3, 10)
        );
    }

    let mut two = timing(31975, 0).to_vec();
    two.extend(timing(31975, 0x10));
    two.push(9);
    let (native, timings) = read(0x13, &[(3, &two)]);
    assert_eq!(timings.len(), 1);
    assert!(!timings[0].preferred && native.0 == 0);
}
