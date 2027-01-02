// SPDX-License-Identifier: MIT
//! BCM2712 HDMI transmitter sequence from drivers/display/phy_sequence.hpp and
//! hdmi_kms_bcm2712.cpp at 1082000a. Both ports run under the shared HDMI lock.
//! Calibration and lane tables from phy_sequence.hpp and output_signal.hpp at 852edf0a.
//! HDMI settings and register sequences retain Cam396's Project Malum credit.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

use super::Plan;
use pectin_driver_audio::hdmi::clock::{PHY_POST, PHY_REFERENCE};

struct Lane {
    data: u32,
    clock: u32,
}

// Data and clock drive in ascending pixel-clock order.
const LANES: [Lane; 3] = [
    Lane {
        data: 0x8082_8700,
        clock: 0x8082_8700,
    },
    Lane {
        data: 0xc087_0000,
        clock: 0xc087_0800,
    },
    Lane {
        data: 0x848f_8700,
        clock: 0x849f_8f00,
    },
];
const PLL: [u32; 9] = [
    0x810c_6000,
    0x00b8_c451,
    0x4640_2e31,
    0x00b8_c005,
    0x4241_0261,
    0xcc02_1001,
    0xc830_1c80,
    0xb080_4444,
    0xf80f_8000,
];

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
    Write(0x1c, Fixed(PHY_REFERENCE)),
    Calibration(0x60),
    Write(0x44, Fixed(0)),
    Write(0x28, Fixed(PHY_POST)),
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
            Calibration(offset) => (offset, PLL.len()),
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

pub fn disable(bus: &impl Bus) {
    for offset in DISABLE {
        bus.write_phy(offset, 0);
    }
}

pub fn has_profile(profile: u32) -> bool {
    (profile as usize) < LANES.len()
}

pub fn program(bus: &impl Bus, plan: &Plan) -> bool {
    let Some(lane) = LANES.get(plan.profile as usize) else {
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
                for (i, &word) in PLL.iter().enumerate() {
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
