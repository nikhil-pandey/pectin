// SPDX-License-Identifier: MIT
//! Admission and notification cases from tests/drivers/hdmi_kms_notify_test.cpp
//! at 2160ada4. Each former process starts with an empty set of mappings.
//! HDMI settings retain Cam396's Project Malum credit.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

use super::model::{ALIGNMENT, Bank::*, Board, MODE, Report, Request, SCHEDULER, STOP};
use core::cell::Cell;

#[test]
fn failed_mappings() {
    let reject = Request {
        accept: false,
        ..Request::default()
    };
    for port in [0, 1] {
        Board::new(0x52, port).request(MODE, reject);
        for chip in [0x53, 0x54] {
            for bank in [
                Hvs, Video, Controller, Hdmi, Dvp, Phy, Rate, Packet, Csc, Valve,
            ] {
                let board = Board::new(chip, port);
                let denied = Request {
                    denied: Some(bank),
                    ..reject
                };
                assert_eq!(board.request(MODE, denied).denials, 1);
                // The mapper reports success without publishing a usable view.
                let empty = Request {
                    empty_success: true,
                    ..denied
                };
                assert_eq!(board.request(MODE, empty).denials, 1);
                board.request(MODE, Request::default());
            }
        }
    }
}

pub(super) fn initial(board: &mut Board) {
    let reject = Request {
        accept: false,
        ..Request::default()
    };
    board.request(
        MODE,
        Request {
            enabled: false,
            ..reject
        },
    );
    let selected = board.port;
    board.port = 2;
    board.request(MODE, reject);
    board.port = selected;
}

pub(super) fn reuse(board: &Board) {
    let caller = Cell::new(MODE);
    let mut report = Report::new();
    board.apply(&caller, Request::default(), &mut report, || {
        let mut reused = caller.get();
        reused.width = 640;
        reused.height = 480;
        caller.set(reused);
    });
    assert_eq!(caller.get().width, 640);
    let later = board.chip == 0x54;
    let plane = [
        if later { 0x490c_c007 } else { 0x4900_c007 },
        0,
        if later { 0xfff0 } else { 0x4000_fff0 },
        0x0437_077f,
        0xc0c0_c0c0,
        if board.port != 0 { 0x0100_0801 } else { 0x401 },
        0,
        7680,
    ];
    assert_eq!(report.initialized().hvs_primary, plane);

    // Reuse an HDMI result for DVI to catch any stale AVI wait bits.
    let dvi = Request {
        notify: false,
        hdmi: false,
        ..Request::default()
    };
    board.apply(&Cell::new(MODE), dvi, &mut report, || unreachable!());
    let result = report.initialized();
    assert_eq!(result.waits.checked, STOP | SCHEDULER | ALIGNMENT);
    assert!(result.ok && result.waits.expired == 0);
}
