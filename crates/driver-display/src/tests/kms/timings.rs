// SPDX-License-Identifier: MIT
//! Mode changes from tests/drivers/hdmi_kms_notify_test.cpp at f0ea123c.
//! HDMI settings retain Cam396's Project Malum credit.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

use super::model::{AVI, Bank::*, Board, HDR, MODE, Request};
use super::waits::wait_matrix;
use crate::modes::{Detail, Timing};

fn boundaries(board: &Board) {
    let normal = Request::default();
    let rejected = Request {
        accept: false,
        ..normal
    };
    for field in 0..6 {
        let mut invalid = MODE;
        match field {
            0 => invalid.width = 0,
            1 => invalid.height = 0,
            2 => invalid.detail.h_blank = 0,
            3 => invalid.detail.v_blank = 0,
            4 => invalid.detail.h_sw = 0,
            _ => invalid.detail.v_sw = 0,
        }
        board.request(invalid, rejected);
    }
    for hz in [24_999_999, 600_000_001] {
        let mut invalid = MODE;
        invalid.detail.pclk_hz = hz;
        board.request(invalid, rejected);
    }
    for horizontal in [false, true] {
        let d = MODE.detail;
        let (front, sync) = if horizontal {
            (d.h_fp, d.h_sw)
        } else {
            (d.v_fp, d.v_sw)
        };
        let smallest = front + sync + 1;
        for (fp, blank, accept) in [
            (front, front + sync, false), // No back porch.
            (front, smallest, true),
            (0, smallest, true),         // A zero front porch is supported.
            (u16::MAX, smallest, false), // Front plus sync overflows 16 bits.
        ] {
            let mut edge = MODE;
            if horizontal {
                edge.detail.h_fp = fp;
                edge.detail.h_blank = blank;
            } else {
                edge.detail.v_fp = fp;
                edge.detail.v_blank = blank;
            }
            board.request(edge, Request { accept, ..normal });
        }
    }

    // Never program a different vertical interval by wrapping a count.
    let mut beyond = MODE;
    beyond.detail.v_sw = 32;
    beyond.detail.v_blank = 33 + beyond.detail.v_fp;
    board.request(beyond, rejected);
    beyond = MODE;
    beyond.detail.v_blank = 512 + beyond.detail.v_sw + beyond.detail.v_fp;
    board.request(beyond, rejected);

    // Invalid descriptors must fail before notification or programming.
    let top = 1u64 << 40;
    let end_aligned = top - 7680 * u64::from(MODE.height);
    for address in [top, end_aligned + 1, u64::MAX] {
        board.request(
            MODE,
            Request {
                address,
                ..rejected
            },
        );
    }
    board.request(
        MODE,
        Request {
            stride: 1 << 17,
            ..rejected
        },
    );
    for slot in [4087, 4095] {
        board.request(MODE, Request { slot, ..rejected });
    }
    board.request(
        MODE,
        Request {
            address: end_aligned,
            slot: 4086,
            ..normal
        },
    );
    board.request(
        MODE,
        Request {
            address: 0,
            ..rejected
        },
    );
    board.request(
        MODE,
        Request {
            stride: 7679,
            ..rejected
        },
    );
    board.request(MODE, normal);
    board.request(
        MODE,
        Request {
            notify: false,
            ..normal
        },
    );
}

fn profiles(board: &Board) {
    // Dimensions, horizontal and vertical intervals, pixel clock, expected
    // vertical register words and polarity. Cover each side of the thresholds.
    let timings = [
        (
            [3840, 2160, 560, 176, 88, 90, 8, 10],
            297_000_000,
            0x0a000870,
            72,
            true,
        ),
        (
            [3840, 2160, 560, 176, 88, 90, 8, 10],
            594_000_000,
            0x0a000870,
            72,
            true,
        ),
        (
            [3840, 2160, 560, 176, 88, 90, 8, 10],
            339_999_000,
            0x0a000870,
            72,
            true,
        ),
        (
            [3840, 2160, 560, 176, 88, 90, 8, 10],
            340_000_000,
            0x0a000870,
            72,
            true,
        ),
        (
            [3840, 2160, 560, 176, 88, 90, 8, 10],
            340_001_000,
            0x0a000870,
            72,
            true,
        ),
        (
            [1920, 1080, 280, 88, 44, 45, 4, 5],
            148_500_000,
            0x05000438,
            36,
            true,
        ),
        (
            [1920, 1080, 720, 528, 44, 45, 4, 5],
            221_999_000,
            0x05000438,
            36,
            true,
        ),
        (
            [1920, 1080, 720, 528, 44, 45, 4, 5],
            222_000_000,
            0x05000438,
            36,
            true,
        ),
        (
            [1920, 1080, 720, 528, 44, 45, 4, 5],
            296_999_000,
            0x05000438,
            36,
            true,
        ),
        (
            [1024, 2160, 160, 48, 32, 62, 3, 10],
            157_860_000,
            0x0a000870,
            49,
            false,
        ),
        (
            [1024, 2160, 160, 48, 32, 62, 3, 10],
            315_710_000,
            0x0a000870,
            49,
            false,
        ),
    ];
    for (
        [width, height, h_blank, h_fp, h_sw, v_blank, v_fp, v_sw],
        pclk_hz,
        first,
        second,
        vpositive,
    ) in timings
    {
        let frame = u64::from(width + h_blank) * u64::from(height + v_blank);
        let actual = Timing {
            width,
            height,
            refresh: ((u64::from(pclk_hz) * 1000 + frame / 2) / frame) as u32,
            detail: Detail {
                h_blank,
                h_fp,
                h_sw,
                v_blank,
                v_fp,
                v_sw,
                pclk_hz,
            },
            flags: 4 | if vpositive { 8 } else { 0 },
            vic: 0,
            ..MODE
        };
        for offset in [0xec, 0xf4, 0xf8, 0x100, 0x104] {
            board.set(Hdmi, offset, u32::MAX);
        }
        for offset in [8, 12, 16, 20, 0x54] {
            board.set(Phy, offset, u32::MAX);
        }
        let trace = board.request(
            actual,
            Request {
                stride: u32::from(width) * 4,
                ..Request::default()
            },
        );
        let (data, clock) = if pclk_hz < 222_000_000 {
            (0x8082_8700, 0x8082_8700)
        } else if pclk_hz < 297_000_000 {
            (0xc087_0000, 0xc087_0800)
        } else {
            (0x848f_8700, 0x849f_8f00)
        };
        for offset in [8, 12, 16] {
            assert_eq!(board.get(Phy, offset), data);
        }
        assert_eq!(board.get(Phy, 20), clock);
        assert_eq!(
            board.get(Phy, 0x54),
            if pclk_hz >= 340_000_000 { 3 } else { 0 }
        );
        // A lower rate can still retire the preceding high-rate configuration.
        assert_eq!(trace.sink_config, if pclk_hz > 340_000_000 { 3 } else { 0 });
        let signs = if vpositive { 0xc000 } else { 0x4000 };
        assert_eq!(
            board.get(Hdmi, 0xec),
            (u32::from(h_fp) << 16) | signs | u32::from(width)
        );
        for offset in [0xf4, 0x100] {
            assert_eq!(board.get(Hdmi, offset), first);
            assert_eq!(board.get(Hdmi, offset + 4), second);
        }
        assert_eq!(board.get(Valve, 0x14), (second << 16) | u32::from(v_sw));
        assert_eq!(
            board.get(Valve, 0x18),
            (u32::from(v_fp) << 16) | u32::from(height)
        );
    }
}

fn refresh_change(board: &Board) {
    board.ceiling.set(648_000_000);
    let boot = Timing {
        width: 2560,
        height: 1080,
        refresh: 60_001,
        detail: Detail {
            h_blank: 160,
            h_fp: 48,
            h_sw: 32,
            v_blank: 31,
            v_fp: 3,
            v_sw: 10,
            pclk_hz: 181_320_000,
        },
        flags: 2 | 4,
        vic: 0,
        preferred: true,
        hdr_peak: 0,
    };
    let mut desktop = boot;
    desktop.refresh = 119_951;
    desktop.detail.v_blank = 64;
    desktop.detail.pclk_hz = 373_250_000;
    desktop.preferred = false;
    for (mode, notify, high) in [
        (boot, false, false),
        (desktop, true, true),
        (boot, true, false),
    ] {
        let trace = board.request(
            mode,
            Request {
                notify,
                stride: 10240,
                ..Request::default()
            },
        );
        assert_eq!(board.get(Phy, 0), 0x4f);
        assert_eq!(board.get(Phy, 4), 0x1cf);
        assert_eq!(board.get(Phy, 0x2c), if high { 0x403 } else { 0x405 });
        assert_eq!(
            board.get(Rate, 0x18),
            if high { 0x99eb_8e38 } else { 0x94fc_71c7 }
        );
        assert_eq!(board.get(Phy, 0x54), if high { 3 } else { 0 });
        assert_eq!(trace.sink_config, if high { 3 } else { 0 });
        assert_eq!((trace.clocks, trace.enabled_clocks), (3, 7));
        assert_eq!(
            trace.rates,
            if high {
                [376_982_500, 300_000_000, 648_000_000]
            } else {
                [183_133_200, 150_000_000, 648_000_000]
            }
        );
        if notify && !high {
            assert_ne!(trace.scdc, 0); // Clear the high-rate configuration on return.
        }
    }
    board.ceiling.set(700_000_000);
}

fn depth_change(board: &Board) {
    let mut hdr = Timing {
        hdr_peak: 0x62,
        ..MODE
    };
    for (timing, ten) in [(hdr, true), (MODE, false)] {
        let trace = board.request(timing, Request::default());
        assert_eq!(
            board.get(Hdmi, 0x18c) & 0x70f,
            if ten { 0x205 } else { 0x200 }
        );
        assert_eq!(
            board.get(Hdmi, 0x198) & 0xffff,
            if ten { 0x0510 } else { 0x0010 }
        );
        assert_eq!(trace.rates[0], if ten { 187_481_250 } else { 149_985_000 });
        let packets = board.get(Hdmi, 0xc4);
        assert_ne!(packets & AVI, 0);
        assert_eq!(packets & HDR != 0, ten);
        // BT.2020 extended colorimetry and the code in the following AVI byte.
        let mask = 0x60c0_0000;
        assert_eq!(board.get(Packet, 2 * 0x24 + 4) & mask == mask, ten);
        if ten {
            // Packet RAM for the peak brightness code 0x62 at 5466c56a.
            let light = [
                0x001a_0187,
                0x4800_02e8,
                0x0039_088a,
                0x9baa_2134,
                0x00fc_1996,
                0x423d_1308,
                0x0001_a040,
                0x01a0_0000,
                0,
            ];
            for (i, word) in light.into_iter().enumerate() {
                assert_eq!(board.get(Packet, 7 * 0x24 + 4 * i as u32), word);
            }
        }
    }
    hdr.detail.pclk_hz = 594_000_000; // 742.5 MHz through the cable.
    board.request(
        hdr,
        Request {
            accept: false,
            ..Request::default()
        },
    );
}

#[test]
fn mode_changes() {
    for chip in [0x53, 0x54] {
        for port in [0, 1] {
            let board = Board::new(chip, port);
            boundaries(&board);
            profiles(&board);
            refresh_change(&board);
            depth_change(&board);

            // Carry the same HDMI and DVI history into the wait matrix as
            // the native caller-reuse and result-reuse checks.
            board.mode(MODE, Request::default());
            board.mode(
                MODE,
                Request {
                    notify: false,
                    hdmi: false,
                    ..Request::default()
                },
            );
            let mut high = MODE;
            high.detail.pclk_hz = 594_000_000;
            let trace = board.request(high, Request::default());
            assert_ne!(trace.scdc, 0);
            wait_matrix(&board);
        }
    }
}
