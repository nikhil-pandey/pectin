// SPDX-License-Identifier: MIT
//! BCM2712 HDMI transmitter sequence from drivers/display/phy_sequence.hpp and
//! hdmi_kms_bcm2712.cpp at 1082000a. Both ports run under the shared HDMI lock.
//! HDMI settings and register sequences retain Cam396's Project Malum credit.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

use super::Plan;

#[repr(C)]
pub struct Lane {
    pub data: u32,
    pub clock: u32,
}

pub trait Bus {
    fn write_phy(&self, offset: u32, value: u32);
    fn write_rate(&self, offset: u32, value: u32);
    fn read_phy(&self, offset: u32) -> Option<u32>;
    fn delay_us(&self, us: u32);
    fn sleep_ms(&self, ms: u32);
}

#[derive(Clone, Copy)]
enum Word {
    Fixed(u32),
    Divider,
    Mode,
    Data,
    Clock,
}

#[derive(Clone, Copy)]
enum Op {
    Write(u32, Word),
    Calibration(u32),
    RateCount(u32),
    PulseLow(u32, u32),
    Sleep(u32),
}

use Op::{Calibration, PulseLow, RateCount, Sleep, Write};
use Word::{Clock, Data, Divider, Fixed, Mode};

// Disable both gates before programming the PLL. Allow one 60 Hz frame
// between opening the two gates. Only the count goes to the rate manager.
const DISABLE: [u32; 2] = [0x04, 0x00];
const ENABLE: [Op; 18] = [
    Write(DISABLE[0], Fixed(0)),
    Write(DISABLE[1], Fixed(0)),
    Write(0x1c, Fixed(0x2036)),
    Calibration(0x60),
    Write(0x44, Fixed(0)),
    Write(0x28, Fixed(9)),
    Write(0x2c, Divider),
    Write(0x54, Mode),
    Write(0x08, Data),
    Write(0x0c, Data),
    Write(0x10, Data),
    Write(0x14, Clock),
    RateCount(0x18),
    Write(0x194, Fixed(1)),
    PulseLow(0x190, 3),
    Write(0x00, Fixed(0x4f)),
    Sleep(17),
    Write(0x04, Fixed(0x1cf)),
];

// Check the actual program at compile time, including every word of the
// calibration block. The only repeated destinations are the two gates.
const _: () = {
    let mut hits = [0_u8; 0x300 / 4];
    let mut rate_written = false;
    let mut total_us = 0_u64;
    let mut step = 0;
    while step < ENABLE.len() {
        let op = ENABLE[step];
        step += 1;
        let (offset, count) = match op {
            Write(offset, _) => (offset, 1),
            Calibration(offset) => (offset, 9),
            PulseLow(offset, us) => {
                assert!(us != 0);
                total_us += us as u64;
                (offset, 1)
            }
            RateCount(offset) => {
                assert!(!rate_written && offset % 4 == 0 && offset < 0x80);
                rate_written = true;
                continue;
            }
            Sleep(ms) => {
                assert!(ms != 0);
                total_us += ms as u64 * 1000;
                continue;
            }
        };
        assert!(offset % 4 == 0);
        let mut index = offset as usize / 4;
        let end = index + count;
        assert!(end <= hits.len());
        while index < end {
            hits[index] += 1;
            if index < 2 {
                assert!(matches!(op, Write(_, Fixed(_))));
            } else {
                assert!(hits[index] == 1);
            }
            index += 1;
        }
    }
    assert!(hits[0] == 2 && hits[1] == 2 && rate_written && total_us == 17_003);
};

pub fn program(bus: &impl Bus, plan: Option<&Plan>, lanes: &[Lane; 3], pll: &[u32; 9]) -> bool {
    let Some(plan) = plan else {
        for offset in DISABLE {
            bus.write_phy(offset, 0);
        }
        return true;
    };
    let Some(lane) = lanes.get(plan.profile as usize) else {
        return false;
    };
    for &op in &ENABLE {
        match op {
            Write(offset, source) => {
                let value = match source {
                    Fixed(value) => value,
                    Divider => plan.divider_word,
                    Mode => plan.word_mode,
                    Data => lane.data,
                    Clock => lane.clock,
                };
                bus.write_phy(offset, value);
            }
            Calibration(offset) => {
                for (i, &word) in pll.iter().enumerate() {
                    bus.write_phy(offset + 4 * i as u32, word);
                }
            }
            RateCount(offset) => bus.write_rate(offset, plan.count_word),
            PulseLow(offset, us) => {
                // level_cycle checks the mapping here, after the earlier writes.
                // Use the same snapshot for both levels even if already asserted.
                let Some(initial) = bus.read_phy(offset) else {
                    return false;
                };
                bus.write_phy(offset, initial & !1);
                bus.delay_us(us);
                bus.write_phy(offset, initial | 1);
            }
            Sleep(ms) => bus.sleep_ms(ms),
        }
    }
    true
}
