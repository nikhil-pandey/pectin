//! Sensor identification, IMX219 mode programming and the existing staged
//! sensor controls from cam_rp1_regs.hpp and cam_rp1_csi.cpp at fa7c578.
//! Port sequencing follows Pectin's cam_rp1_csi.cpp at 1d9bf3dc (MIT).
#![forbid(unsafe_code)]

use crate::capture::{self, Bus, Layout};
use crate::i2c::{Master, Status};

const IMX219: u32 = 1;
const OV5647: u32 = 2;
const IMX708: u32 = 3;
const IMX477: u32 = 4;
const IMX296: u32 = 5;

pub struct Sensor {
    pub id: u32,
    pub address: u8,
    pub register: u16,
    pub little_endian: bool,
    pub mask: u16,
    pub shift: u16,
    pub expected: u16,
    pub vcm_address: u8,
}

#[repr(C)]
#[derive(Default)]
pub struct Probe {
    pub id: u32,
    pub raw: u16,
    pub mono: bool,
    pub vcm: bool,
    pub index: u32,
}

pub fn probe(
    bus: &mut Master<'_, impl Bus>,
    sensors: impl Iterator<Item = Sensor>,
    enter_standby: bool,
) -> Probe {
    for (index, sensor) in sensors.enumerate() {
        let mut bytes = [0; 2];
        if bus.transfer(sensor.address, &sensor.register.to_be_bytes(), &mut bytes) != Status::Ok {
            continue;
        }
        let raw = if sensor.little_endian {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        };
        if raw.wrapping_shr(sensor.shift.into()) & sensor.mask != sensor.expected {
            continue;
        }
        let vcm = sensor.vcm_address != 0
            && bus.transfer(sensor.vcm_address, &[2], &mut [0]) == Status::Ok;
        // The port puts a detected sensor into standby after checking for
        // a lens controller. A failed write does not undo identification.
        if enter_standby {
            stream(bus, sensor.id, false);
        }
        return Probe {
            id: sensor.id,
            raw,
            mono: sensor.id == IMX296 && raw & 0x8000 != 0,
            vcm,
            index: index as u32,
        };
    }
    Probe::default()
}

#[repr(C)]
pub struct Mode {
    pub name: *const u8,
    pub width: u16,
    pub height: u16,
    pub fps: u16,
    pub left: u16,
    pub top: u16,
    pub crop_width: u16,
    pub crop_height: u16,
    pub bin_h: u8,
    pub bin_v: u8,
    pub line_length: u16,
    pub vts: u16,
    pub mipi_dt: u8,
    pub bpp: u8,
}

#[repr(C)]
pub struct Configured {
    pub index: u32,
    pub status: Status,
    pub layout: Layout,
}

/// Only IMX219 has a verified mode table. An unknown mode on that sensor
/// selects the first preset, including its frame geometry.
pub fn configure(
    bus: &mut Master<'_, impl Bus>,
    id: u32,
    modes: &[Mode],
    index: u32,
    bars: bool,
) -> Configured {
    let index = if (index as usize) < modes.len() {
        index
    } else {
        0
    };
    let mut result = Configured {
        index,
        status: Status::InvalidArg,
        layout: Layout {
            stride: 0,
            bytes: 0,
        },
    };
    if id == IMX219
        && let Some(mode) = modes.get(index as usize)
    {
        result.status = program_imx219(bus, mode, bars);
        if result.status == Status::Ok {
            result.layout = capture::layout(mode.width.into(), mode.height.into(), mode.bpp);
        }
    }
    result
}

// Modified from Zephyr's imx219_vendor_regs (drivers/video/imx219.c,
// b1f715b45efc9d36f757394d7128609842fdc76c) via Pectin's imx219_tune.
// Only the twelve vendor tuning values are retained, apart from clocks
// and the documented access sequence.
// Copyright (c) 2022-2023 Circuit Valley
// Copyright (c) 2024-2025 tinyVision.ai Inc.
// Apache-2.0, see third_party/licenses/zephyr.txt.
#[rustfmt::skip]
const TUNING: &[(u16, u8)] = &[
    (0x455e, 0x00), (0x471e, 0x4b), (0x4767, 0x0f),
    (0x4750, 0x14), (0x4540, 0x00), (0x47b4, 0x14),
    (0x4713, 0x30), (0x478b, 0x10), (0x478f, 0x10),
    (0x4793, 0x10), (0x4797, 0x0e), (0x479b, 0x0e),
];

pub fn standby(mut write: impl FnMut(u8, u16, u8) -> Status) -> Status {
    // IMX219PQH5-C p. 41. Access keys, mask and PLL bytes are individual transactions.
    const UNLOCK: &[(u16, u8)] = &[
        (0x0100, 0),
        (0x30eb, 5),
        (0x30eb, 12),
        (0x300a, 0xff),
        (0x300b, 0xff),
        (0x30eb, 5),
        (0x30eb, 9),
    ];
    const INPUT_MHZ: u8 = 24;
    const DIVIDER: u8 = 3;
    const LINK_MHZ: u32 = 456;
    const PIXELS: u8 = 5;
    const MULTIPLIER: u8 = (LINK_MHZ / (INPUT_MHZ / DIVIDER) as u32) as u8;
    const _: () = assert!(LINK_MHZ * 2_000_000 / PIXELS as u32 == 182_400_000);
    const CLOCKS: &[(u16, u8)] = &[
        (0x012a, INPUT_MHZ),
        (0x012b, 0),
        (0x0301, PIXELS),
        (0x0303, 1),
        (0x0304, DIVIDER),
        (0x0305, DIVIDER),
        (0x0306, 0),
        (0x0307, MULTIPLIER),
        (0x030b, 1),
        (0x030c, 0),
        (0x030d, 2 * MULTIPLIER),
        (0x0114, 1),
        (0x0158, 1),
        (0x0159, 0),
        (0x0172, 0),
    ];
    for sequence in [UNLOCK, TUNING, CLOCKS] {
        for &(reg, value) in sequence {
            let status = write(0x10, reg, value);
            if status != Status::Ok {
                return status;
            }
        }
    }
    Status::Ok
}

pub fn max_exposure(vts: u16) -> u32 {
    u32::from(vts).saturating_sub(4).max(4)
}

pub fn clamp_exposure(lines: u32, vts: u16) -> u16 {
    lines.clamp(4, max_exposure(vts)) as u16
}

pub fn gain_register(gain: u32, scale: u32, maximum: u32) -> u16 {
    if gain <= 256 {
        return 0;
    }
    let denominator = (scale * 256 + gain / 2) / gain;
    scale.saturating_sub(denominator).min(maximum) as u16
}

#[cfg(test)]
pub fn register_gain(reg: u8) -> u32 {
    let denominator = 256 - u32::from(reg.min(232));
    (65536 + denominator / 2) / denominator
}

fn program_imx219(bus: &mut Master<'_, impl Bus>, mode: &Mode, bars: bool) -> Status {
    let status = standby(|address, reg, value| bus.byte(address, reg, value));
    if status != Status::Ok {
        return status;
    }
    let end_x = mode.left.wrapping_add(mode.crop_width).wrapping_sub(1);
    let end_y = mode.top.wrapping_add(mode.crop_height).wrapping_sub(1);
    let format = u16::from_be_bytes([mode.bpp; 2]);
    let exposure = clamp_exposure(u32::from(mode.vts) / 2, mode.vts);
    // The geometry and format pairs are single big-endian transactions.
    for (reg, value) in [
        (0x0160, mode.vts),
        (0x0162, mode.line_length),
        (0x0164, mode.left),
        (0x0166, end_x),
        (0x0168, mode.top),
        (0x016a, end_y),
        (0x016c, mode.width),
        (0x016e, mode.height),
        (0x0174, u16::from(mode.bin_h)),
        (0x0175, u16::from(mode.bin_v)),
        (0x018c, format),
        (0x0309, u16::from(mode.bpp)),
        (0x0624, mode.width),
        (0x0626, mode.height),
        (0x0600, if bars { 2 } else { 0 }),
        (0x015a, exposure),
        (0x0157, 0),
    ] {
        let status = match reg {
            0x0174 | 0x0175 | 0x0309 | 0x0157 => bus.byte(0x10, reg, value as u8),
            _ => bus.word(0x10, reg, value),
        };
        if status != Status::Ok {
            return status;
        }
    }
    Status::Ok
}

pub fn stream(bus: &mut Master<'_, impl Bus>, id: u32, on: bool) -> Status {
    match id {
        IMX219 => bus.byte(0x10, 0x0100, on.into()),
        OV5647 => {
            // The original staged hook checks only the final mode-select write.
            if on {
                bus.byte(0x36, 0x4800, 4);
                bus.byte(0x36, 0x4202, 0);
            } else {
                bus.byte(0x36, 0x4202, 0x0f);
                bus.byte(0x36, 0x4800, 0x25);
            }
            bus.byte(0x36, 0x0100, on.into())
        }
        IMX708 | IMX477 => bus.byte(0x1a, 0x0100, on.into()),
        IMX296 => bus.byte(0x1a, 0x3000, (!on).into()),
        _ => Status::InvalidArg,
    }
}

pub fn stop(bus: &mut Master<'_, impl Bus>, id: u32) {
    // The receiver must retire even when sensor shutdown fails.
    if (IMX219..=IMX296).contains(&id) && bus.init(false) {
        stream(bus, id, false);
    }
}

pub enum Control {
    Exposure,
    Gain,
}

pub fn control(
    bus: &mut Master<'_, impl Bus>,
    id: u32,
    ready: &mut bool,
    control: Control,
    value: u32,
    vts: u16,
) -> bool {
    if !(IMX219..=IMX296).contains(&id) {
        return false;
    }
    // Readiness belongs to the port. Once initialized, even a failed
    // write or a staged IMX296 control leaves the controller ready.
    if !*ready {
        if !bus.init(false) {
            return false;
        }
        *ready = true;
    }
    let status = match control {
        Control::Exposure => exposure(bus, id, value, if vts == 0 { 1763 } else { vts }),
        Control::Gain => gain(bus, id, value),
    };
    status == Status::Ok
}

fn exposure(bus: &mut Master<'_, impl Bus>, id: u32, lines: u32, vts: u16) -> Status {
    match id {
        IMX219 => bus.word(0x10, 0x015a, clamp_exposure(lines, vts)),
        OV5647 => {
            let [_, high, middle, low] = ((lines & 0xffff) << 4).to_be_bytes();
            for (reg, value) in [(0x3500, high), (0x3501, middle), (0x3502, low)] {
                let status = bus.byte(0x36, reg, value);
                if status != Status::Ok {
                    return status;
                }
            }
            Status::Ok
        }
        IMX708 | IMX477 => bus.word(0x1a, 0x0202, clamp_exposure(lines, vts)),
        _ => Status::InvalidArg,
    }
}

fn gain(bus: &mut Master<'_, impl Bus>, id: u32, gain: u32) -> Status {
    match id {
        IMX219 => bus.byte(0x10, 0x0157, gain_register(gain, 256, 232) as u8),
        OV5647 => bus.word(0x36, 0x350a, ((gain >> 4) & 0x3ff).max(16) as u16),
        IMX708 | IMX477 => bus.word(0x1a, 0x0204, gain_register(gain, 1024, 978)),
        _ => Status::InvalidArg,
    }
}
