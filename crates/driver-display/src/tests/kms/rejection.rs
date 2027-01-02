// SPDX-License-Identifier: MIT
//! Forced late rejections from tests/drivers/hdmi_kms_notify_test.cpp at 521ceb41.

use super::model::{Board, Failure, MODE, Request};

#[test]
fn late_rejections() {
    for chip in [0x53, 0x54] {
        for port in [0, 1] {
            let board = Board::new(chip, port);
            for fault in [Failure::Avi, Failure::Plan, Failure::Profile] {
                board.request(
                    MODE,
                    Request {
                        accept: false,
                        failure: Some(fault),
                        ..Request::default()
                    },
                );
            }
        }
    }
}
