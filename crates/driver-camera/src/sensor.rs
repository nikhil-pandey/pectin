//! Sensor identification, IMX219 mode programming and the existing staged
//! sensor controls from cam_rp1_regs.hpp and cam_rp1_csi.cpp at fa7c578.
//! Port sequencing follows Pectin's cam_rp1_csi.cpp at 1d9bf3dc (MIT).
#![forbid(unsafe_code)]

use crate::capture::{self, Bus, Layout};
use crate::i2c::{Master, Status};

#[cfg(test)]
mod tests;

const IMX219: u32 = 1;
const OV5647: u32 = 2;
const IMX708: u32 = 3;
const IMX477: u32 = 4;
const IMX296: u32 = 5;

const RAW10: u8 = 0x2b;
const RAW12: u8 = 0x2c;

#[repr(u8)]
pub enum Order {
    BigEndian,
    LittleEndian,
}

#[repr(C)]
pub struct Sensor {
    pub id: u32,
    pub name: *const u8,
    pub label: *const u8,
    pub address: u8,
    pub register: u16,
    pub order: Order,
    pub mask: u16,
    pub shift: u16,
    pub expected: u16,
    pub vcm: u8,
    pub lanes: u8,
    pub mhz: u32,
    pub data_type: u8,
    pub ready: bool,
}

// Probe order and modes from drivers/camera/cam_rp1_regs.hpp at d1d7cff2.
// Register addresses and chip IDs follow raspberrypi/linux drivers/media/i2c/
// {imx219,ov5647,imx708,imx477,imx296}.c. The native driver retains the
// selected immutable entry, including its static C strings, after probing.
const SENSORS: &[Sensor; 5] = &[
    Sensor {
        id: IMX219,
        name: c"imx219".as_ptr().cast(),
        label: c"Raspberry Pi Camera Module v2 (IMX219)".as_ptr().cast(),
        address: 0x10,
        register: 0x0000,
        order: Order::BigEndian,
        mask: 0xffff,
        shift: 0,
        expected: 0x0219,
        vcm: 0,
        lanes: 2,
        mhz: 456,
        data_type: RAW10,
        ready: true,
    },
    Sensor {
        id: OV5647,
        name: c"ov5647".as_ptr().cast(),
        label: c"Raspberry Pi Camera Module v1 (OV5647)".as_ptr().cast(),
        address: 0x36,
        register: 0x300a,
        order: Order::BigEndian,
        mask: 0xffff,
        shift: 0,
        expected: 0x5647,
        vcm: 0,
        lanes: 2,
        mhz: 280,
        data_type: RAW10,
        ready: false,
    },
    Sensor {
        id: IMX708,
        name: c"imx708".as_ptr().cast(),
        label: c"Raspberry Pi Camera Module 3 (IMX708)".as_ptr().cast(),
        address: 0x1a,
        register: 0x0016,
        order: Order::BigEndian,
        mask: 0xffff,
        shift: 0,
        expected: 0x0708,
        vcm: 0x0c, // DW9807
        lanes: 2,
        mhz: 450,
        data_type: RAW10,
        ready: false,
    },
    Sensor {
        id: IMX477,
        name: c"imx477".as_ptr().cast(),
        label: c"Raspberry Pi HQ Camera (IMX477)".as_ptr().cast(),
        address: 0x1a,
        register: 0x0016,
        order: Order::BigEndian,
        mask: 0xffff,
        shift: 0,
        expected: 0x0477,
        vcm: 0,
        lanes: 2,
        mhz: 450,
        data_type: RAW12,
        ready: false,
    },
    Sensor {
        id: IMX296,
        name: c"imx296".as_ptr().cast(),
        label: c"Raspberry Pi Global Shutter Camera (IMX296)"
            .as_ptr()
            .cast(),
        address: 0x1a,
        register: 0x3148,
        order: Order::LittleEndian,
        mask: 0x01ff,
        shift: 6,
        expected: 296,
        vcm: 0,
        lanes: 1,
        mhz: 594,
        data_type: RAW10,
        ready: false,
    },
];

#[repr(C)]
#[derive(Default)]
pub struct Probe {
    pub id: u32,
    pub entry: Option<&'static Sensor>,
    pub raw: u16,
    pub mono: bool,
    pub vcm: bool,
}

pub fn probe_port(bus: &mut Master<'_, impl Bus>) -> Probe {
    let result = probe(bus);
    // Check the lens controller before requesting standby. A failed write
    // leaves the sensor identification intact.
    if result.entry.is_some() {
        stream(bus, result.id, false);
    }
    result
}

fn probe(bus: &mut Master<'_, impl Bus>) -> Probe {
    for sensor in SENSORS {
        let mut bytes = [0; 2];
        if bus.transfer(sensor.address, &sensor.register.to_be_bytes(), &mut bytes) != Status::Ok {
            continue;
        }
        let raw = if matches!(sensor.order, Order::LittleEndian) {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        };
        if raw.wrapping_shr(sensor.shift.into()) & sensor.mask != sensor.expected {
            continue;
        }
        let vcm = sensor.vcm != 0 && bus.transfer(sensor.vcm, &[2], &mut [0]) == Status::Ok;
        return Probe {
            id: sensor.id,
            raw,
            mono: sensor.id == IMX296 && raw & 0x8000 != 0,
            vcm,
            entry: Some(sensor),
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

// Sony IMX219 at 30 fps with 2x2 binning. Both modes use the original
// 3448-pixel line length and 1763-line frame period.
const MODES: &[Mode; 2] = &[
    Mode {
        name: c"1640x1232@30 (2x2 full-FoV)".as_ptr().cast(),
        width: 1640,
        height: 1232,
        fps: 30,
        left: 0,
        top: 0,
        crop_width: 3280,
        crop_height: 2464,
        bin_h: 1,
        bin_v: 1,
        line_length: 3448,
        vts: 1763,
        mipi_dt: RAW10,
        bpp: 10,
    },
    Mode {
        name: c"1280x720@30 (2x2 16:9)".as_ptr().cast(),
        width: 1280,
        height: 720,
        fps: 30,
        left: 360,
        top: 512,
        crop_width: 2560,
        crop_height: 1440,
        bin_h: 1,
        bin_v: 1,
        line_length: 3448,
        vts: 1763,
        mipi_dt: RAW10,
        bpp: 10,
    },
];

#[repr(C)]
pub struct Configured {
    pub mode: &'static Mode,
    pub status: Status,
    pub layout: Layout,
}

/// Only IMX219 has a verified mode table. An unknown mode on that sensor
/// selects the first preset, including its frame geometry.
pub fn configure(bus: &mut Master<'_, impl Bus>, id: u32, index: u32, bars: bool) -> Configured {
    let mode = MODES.get(index as usize).unwrap_or(&MODES[0]);
    let mut result = Configured {
        mode,
        status: Status::InvalidArg,
        layout: Layout {
            stride: 0,
            bytes: 0,
        },
    };
    if id == IMX219 {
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
