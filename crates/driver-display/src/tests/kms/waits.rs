// SPDX-License-Identifier: MIT
//! Poll budgets and FIFO histories from tests/drivers/hdmi_kms_notify_test.cpp
//! at f0ea123c. Only the prefix through the first failed check may run.
#![forbid(unsafe_code)]

use super::model::{ACTIVE, ALIGNMENT, Bank, Board, IDLE, MODE, Request, SCHEDULER, STOP};

fn poll(checked: &mut u8, expired: &mut u8, request: &Request, bit: u8, count: u32, limit: u32) {
    if *expired != 0 {
        assert_eq!(count, 0);
        return;
    }
    *checked |= bit;
    *expired = request.faults & bit;
    assert_eq!(
        count,
        if *expired != 0 || request.last & bit != 0 {
            limit
        } else {
            1
        }
    );
}

fn check_waits(board: &Board, hdmi: bool, faults: u8, last: u8, fifo: u32, hz: u32) {
    let mut timing = MODE;
    timing.detail.pclk_hz = hz;
    let request = Request {
        address: 0x1_2345_0000,
        hdmi,
        faults,
        last,
        fifo,
        ..Request::default()
    };
    let (out, trace) = board.mode(timing, request);
    let mut checked = 0;
    let mut expired = 0;
    poll(&mut checked, &mut expired, &request, STOP, trace.stop, 6);
    assert_eq!(trace.arms, u32::from(expired == 0));
    if expired != 0 {
        assert_eq!((trace.clocks, trace.resets), (0, 0));
    } else {
        let controls = [[0x30, 0x50], [0x100, 0x140]];
        let offset = controls[usize::from(board.chip == 0x54)][board.port as usize];
        assert_ne!(board.get(Bank::Hvs, offset) & (1 << 31), 0);
        let high = u64::from(out.hvs_primary[5] & 0xff);
        assert_eq!(
            (high << 32) | u64::from(out.hvs_primary[6]),
            request.address
        );
    }

    poll(
        &mut checked,
        &mut expired,
        &request,
        SCHEDULER,
        trace.scheduler,
        201,
    );
    if hdmi {
        poll(&mut checked, &mut expired, &request, IDLE, trace.idle, 51);
        assert_eq!(trace.packet_words, if expired != 0 { 0 } else { 9 });
        assert_eq!(trace.enables, u32::from(expired == 0));
        poll(
            &mut checked,
            &mut expired,
            &request,
            ACTIVE,
            trace.active,
            51,
        );
    } else {
        assert_eq!(
            (trace.idle, trace.active, trace.packet_words, trace.enables),
            (0, 0, 0, 0)
        );
    }
    if expired != 0 {
        assert_eq!(trace.fifo_reads, 0);
    } else {
        checked |= ALIGNMENT;
        // Bit zero is the initial read, outside the eleven-poll budget.
        let mut polls = 1;
        while polls <= 11 && fifo & (1 << polls) == 0 {
            polls += 1;
        }
        if polls > 11 {
            expired = ALIGNMENT;
        }
        assert_eq!(trace.fifo_reads, 1 + if expired != 0 { 11 } else { polls });
    }
    assert_eq!((out.waits.checked, out.waits.expired), (checked, expired));
    assert_eq!(out.ok, expired == 0);
}

pub(super) fn wait_matrix(board: &Board) {
    for hdmi in [false, true] {
        // For each combination of misses match on the first or the final sample.
        for faults in 0..32 {
            for last in [0, 31] {
                let fifo = if faults & ALIGNMENT != 0 {
                    0
                } else if last != 0 {
                    1 << 11
                } else {
                    2
                };
                check_waits(board, hdmi, faults, last, fifo, MODE.detail.pclk_hz);
            }
        }
        for history in 0..4096 {
            check_waits(board, hdmi, 0, 0, history, MODE.detail.pclk_hz);
        }
    }

    // Vary three preceding poll delays independently for each missed FIFO.
    let rates = [
        25_000_000,
        25_000_001,
        25_175_000,
        74_250_000,
        148_499_999,
        148_500_000,
        148_500_001,
        221_999_999,
        222_000_000,
        222_000_001,
        234_590_000,
        241_500_000,
        296_999_999,
        297_000_000,
        297_000_001,
        319_750_000,
        339_999_999,
        340_000_000,
        340_000_001,
        594_000_000,
        599_999_999,
        600_000_000,
    ];
    let mut low = 0;
    for hz in rates {
        for last in 0..8 {
            check_waits(board, true, 0, last, 0, hz);
            low += 1;
        }
    }
    std::println!(
        "PASS chip={} port={} 128 wait combinations, 8192 FIFO histories, {low} all-low FIFO starts unconfirmed",
        board.chip,
        board.port
    );
}
