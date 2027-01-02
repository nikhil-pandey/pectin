// SPDX-License-Identifier: MIT
//! Mode requests and register images from tests/drivers/hdmi_kms_notify_test.cpp
//! at 5466c56a. The register model observes the ordered writes and notifications
//! under the lock. Keep expected words independent of the Rust builders.
//! HDMI settings retain Cam396's Project Malum credit.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.

mod admission;
mod model;
mod rejection;
mod timings;
mod waits;

use crate::link::sink::{Phase, State};
use crate::link::{self, Axis, PlaneRequest, Rates, Request, Storage, raster};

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

// check_paired_start from hdmi_kms_notify_test.cpp at 67c66f0e. No later
// operation may run if either stop, the clock change or either restart fails.
#[test]
fn paired_start() {
    use crate::link::drive::{Pair, Stage, paired};
    const COMPLETE: usize = 5;
    for fail in 0..=COMPLETE {
        let mut next = 0;
        let step = |current| {
            let index = match current {
                Stage::StopSecondary => 0,
                Stage::StopPrimary => 1,
                Stage::Clocks => 2,
                Stage::StartPrimary => 3,
                Stage::StartSecondary => 4,
            };
            assert_eq!(next, index);
            next += 1;
            index != fail
        };
        assert_eq!(paired(false, |_| panic!("unprepared pair")), Pair::Rejected);
        let result = paired(true, step);
        if fail == COMPLETE {
            assert_eq!(result, Pair::Complete);
            assert_eq!(next, COMPLETE);
        } else {
            assert_eq!(result, Pair::Uncertain);
            assert_eq!(next, fail + 1);
        }
    }
}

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

// The three clock bands include two distinct boundaries at 340 MHz. The
// transmitter changes word mode there and requests scrambling only above it.
#[test]
fn clock_bands() {
    let axis = |active, blanking, front, sync| Axis {
        active,
        blanking,
        front,
        sync,
    };
    let wide = (axis(3840, 560, 176, 88), axis(2160, 90, 8, 10));
    let hd = (HD.h, HD.v);
    let long = (axis(1920, 720, 528, 44), HD.v);
    let tall = (axis(1024, 160, 48, 32), axis(2160, 62, 3, 10));

    for ((h, v), hz, profile, first, second, vpositive) in [
        (wide, 297_000_000, 2, 0x0a00_0870, 72, true),
        (wide, 594_000_000, 2, 0x0a00_0870, 72, true),
        (wide, 339_999_000, 2, 0x0a00_0870, 72, true),
        (wide, 340_000_000, 2, 0x0a00_0870, 72, true),
        (wide, 340_001_000, 2, 0x0a00_0870, 72, true),
        (hd, 148_500_000, 0, 0x0500_0438, 36, true),
        (long, 221_999_000, 0, 0x0500_0438, 36, true),
        (long, 222_000_000, 1, 0x0500_0438, 36, true),
        (long, 296_999_000, 1, 0x0500_0438, 36, true),
        (tall, 157_860_000, 0, 0x0a00_0870, 49, false),
        (tall, 315_710_000, 2, 0x0a00_0870, 49, false),
    ] {
        let request = Request {
            h,
            v,
            hz,
            vpositive,
            ..HD
        };
        let image = raster(&request, ADDRESS, u32::from(h.active) * 4).unwrap();
        let signs = if vpositive { 0xc000 } else { 0x4000 };
        assert_eq!(
            image.x1,
            u32::from(h.front) << 16 | signs | u32::from(h.active)
        );
        assert_eq!((image.y1, image.y2, image.y2alt), (first, second, second));
        assert_eq!(image.counts[2], second << 16 | u32::from(v.sync));
        assert_eq!(
            image.counts[3],
            u32::from(v.front) << 16 | u32::from(v.active)
        );
        let plan = link::make_plan(hz).unwrap();
        assert_eq!(plan.profile, profile);
        assert_eq!(plan.word_mode, if hz >= 340_000_000 { 3 } else { 0 });
        assert_eq!(
            link::classify(hz.into()) == link::Rate::High,
            hz > 340_000_000
        );
        if hz == HD.hz {
            assert_eq!((plan.divider_word, plan.count_word), (0x407, 0x9810_0000));
        }
    }
}

// Replay the 60 → 120 → 60 Hz switch with the same SCDC state across all
// three requests. Every write in the original transport model is acknowledged.
#[test]
fn refresh_change() {
    let mut sink = State::default();
    for (hz, divider, count, first, second, writes) in [
        (
            181_320_000,
            0x405,
            0x94fc_71c7,
            183_133_200,
            150_000_000,
            &[][..],
        ),
        (
            373_250_000,
            0x403,
            0x99eb_8e38,
            376_982_500,
            300_000_000,
            &[3, 3][..],
        ),
        (
            181_320_000,
            0x405,
            0x94fc_71c7,
            183_133_200,
            150_000_000,
            &[0][..],
        ),
    ] {
        let plan = link::make_plan(hz).unwrap();
        assert_eq!((plan.divider_word, plan.count_word), (divider, count));
        let rates = link::clock_request(hz, 0, 648_000_000, 648_000_000, false, Rates::default());
        assert_eq!(
            (rates.first, rates.second, rates.third),
            (first, second, 648_000_000)
        );

        let high = link::classify(hz.into()) == link::Rate::High;
        assert_eq!(plan.word_mode, if high { 3 } else { 0 });
        let mut expected = writes.iter();
        for phase in [Phase::Retire, Phase::Prepare, Phase::Live] {
            if phase == Phase::Prepare && !high {
                continue;
            }
            let step = sink.step(phase, hz.into(), high, 0, false);
            if step.phase != Phase::Done {
                assert_eq!((step.offset, step.delay_ms), (0x20, 0));
                assert_eq!(expected.next(), Some(&step.value));
                let done = sink.step(step.phase, hz.into(), high, step.writes, true);
                assert!(done.phase == Phase::Done && done.success);
                assert_eq!(done.writes, 1);
            }
        }
        assert_eq!(expected.next(), None);
    }
}

#[test]
fn depth_change() {
    for (ten, hz, expected_rate, avi) in [
        (true, 185_625_000, 187_481_250, 0x68e8_000f),
        (false, 148_500_000, 149_985_000, 0x0828_002f),
    ] {
        let rates = link::clock_request(hz, 0, 700_000_000, 700_000_000, false, Rates::default());
        assert_eq!(rates.first, expected_rate);
        assert_eq!(
            link::metadata(1920, 1080, 16, ten).unwrap(),
            [0x000d_0282, avi, 16, 0, 0, 0, 0, 0, 0]
        );
    }
    // A 594 MHz pixel clock would require a 742.5 MHz HDR10 link.
    assert!(!link::permits(742_500_000, 0, true));
}

#[test]
fn primary_snapshot() {
    for later in [false, true] {
        for port in [0, 1] {
            let image = link::plane(&PlaneRequest {
                address: ADDRESS,
                width: 1920,
                height: 1080,
                stride: 7680,
                context: 0xc0c0_c0c0,
                port,
                later,
                ten_bits: false,
            })
            .unwrap();
            let command = if later { 0x490c_c007 } else { 0x4900_c007 };
            let alpha = if later { 0xfff0 } else { 0x4000_fff0 };
            let high = if port == 0 { 0x401 } else { 0x0100_0801 };
            assert_eq!(
                &image.words[..8],
                &[command, 0, alpha, 0x0437_077f, 0xc0c0_c0c0, high, 0, 7680]
            );
        }
    }
}
