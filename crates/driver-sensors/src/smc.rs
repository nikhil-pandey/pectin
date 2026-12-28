//! AppleSMC selector 2 command and value policy. The native service owns the
//! key catalogue, handles user buffers, and reads hardware only when requested.
#![forbid(unsafe_code)]

use crate::fan::Telemetry;

#[repr(u8)]
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    KeyCount,
    SocTempFlt,
    SocTempSp78,
    NvmeTempFlt,
    VddCoreVolt,
    VddCoreCurr,
    FanNum,
    FanActualRpm,
    FanTargetRpm,
    FanMode,
}

#[repr(C)]
pub(crate) struct Key {
    pub(crate) code: u32,
    pub(crate) data_type: u32,
    pub(crate) size: u32,
    pub(crate) kind: Kind,
    pub(crate) require_nvme: bool,
    pub(crate) require_fan: bool,
}

pub(crate) type Keys = [Key; 13];

pub(crate) struct Directory<'a> {
    pub(crate) keys: &'a Keys,
    pub(crate) has_nvme: bool,
    pub(crate) fan: &'a Telemetry,
}

impl<'a> Directory<'a> {
    pub(crate) fn active(&self) -> impl Iterator<Item = &'a Key> {
        self.keys.iter().filter(|key| {
            if (key.require_nvme && !self.has_nvme) || (key.require_fan && !self.fan.active) {
                return false;
            }
            match key.kind {
                Kind::FanActualRpm => self.fan.measured,
                Kind::FanTargetRpm => self.fan.controllable || self.fan.manual,
                Kind::FanMode => self.fan.automatic,
                _ => true,
            }
        })
    }

    pub(crate) fn count(&self) -> u32 {
        self.active().count() as u32
    }

    pub(crate) fn by_code(&self, code: u32) -> Option<&'a Key> {
        self.active().find(|key| key.code == code)
    }

    pub(crate) fn by_index(&self, index: u32) -> Option<&'a Key> {
        self.active().nth(index as usize)
    }
}

// Attributes observed on Mac17,7. Advertise writable controls only when available.
pub(crate) fn attributes(kind: Kind, fan: &Telemetry) -> u8 {
    match kind {
        Kind::FanMode if fan.controllable || fan.manual => 0xd0,
        Kind::FanTargetRpm if fan.controllable => 0xd4,
        Kind::FanActualRpm | Kind::FanTargetRpm => 0x84,
        _ => 0x80,
    }
}

// The sign is included in the exponent test, rejecting negative values.
// Round the binary32 fraction to the nearest whole RPM with integer shifts.
pub(crate) fn target_rpm(bits: u32) -> u32 {
    let exponent = bits >> 23;
    if !(127..=150).contains(&exponent) {
        return 0;
    }
    let shift = 150 - exponent;
    ((bits & 0x7f_ffff) + 0x80_0000 + ((1 << shift) >> 1)) >> shift
}

// XNU does not save floating-point state on entry. Preserve the original
// normalization, half-up rounding and significand carry using integer arithmetic.
fn ratio_bits(mut num: u64, mut den: u64) -> u32 {
    if num == 0 || den == 0 {
        return 0;
    }
    let mut exponent = 0i32;
    while ((num | den) >> 38) != 0 {
        num >>= 1;
        den >>= 1;
        if den == 0 {
            return 0;
        }
    }
    while num < den {
        num <<= 1;
        exponent -= 1;
    }
    while num >= den << 1 {
        den <<= 1;
        exponent += 1;
    }
    let mut significand = 0;
    for bit in (0..24).rev() {
        if num >= den {
            significand |= 1 << bit;
            num -= den;
        }
        num <<= 1;
    }
    if num >= den {
        significand += 1;
        if significand == 1 << 24 {
            significand >>= 1;
            exponent += 1;
        }
    }
    match exponent + 127 {
        ..=0 => 0,
        255.. => 0x7f80_0000,
        biased => ((biased as u32) << 23) | (significand & 0x7f_ffff),
    }
}

pub(crate) fn temperature_valid(millic: u32) -> bool {
    (1..125_000).contains(&millic)
}

pub(crate) fn hid_temperature(millic: u32) -> i32 {
    if temperature_valid(millic) {
        ((u64::from(millic) << 16) / 1000) as i32
    } else {
        0
    }
}

// The unused version and power limit records have no fields read by this driver.
#[repr(C)]
pub(crate) struct Data {
    pub(crate) key: u32,
    header: [u8; 24],
    pub(crate) size: u32,
    pub(crate) data_type: u32,
    pub(crate) attributes: u8,
    padding: [u8; 3],
    pub(crate) result: u8,
    status: u8,
    pub(crate) command: u8,
    reserved: u8,
    pub(crate) index: u32,
    pub(crate) bytes: [u8; 32],
}

const READ: u8 = 5;
const WRITE: u8 = 6;
const FROM_INDEX: u8 = 8;
const INFO: u8 = 9;
const KEY_NOT_FOUND: u8 = 0x84;
const NOT_WRITABLE: u8 = 0x86;
const WRONG_SIZE: u8 = 0x87;
// libSMC recognizes only this result as the end of the directory.
const PAST_END: u8 = 0xb8;

#[repr(u32)]
pub(crate) enum Action {
    Done,
    BadArgument,
    SocTempFlt,
    SocTempSp78,
    NvmeTempFlt,
    Voltage,
    Current,
    SetMode,
    SetTarget,
}

#[repr(C)]
pub(crate) struct Decision {
    pub(crate) action: Action,
    pub(crate) value: u32,
}

impl Decision {
    fn new(action: Action) -> Self {
        Self { action, value: 0 }
    }
}

impl Data {
    fn write_request(&self, key: &Key, out: &mut Self) -> Decision {
        let action = match key.kind {
            Kind::FanMode => Action::SetMode,
            Kind::FanTargetRpm => Action::SetTarget,
            _ => {
                out.result = NOT_WRITABLE;
                return Decision::new(Action::Done);
            }
        };
        if self.size != key.size {
            out.result = WRONG_SIZE;
            return Decision::new(Action::Done);
        }
        if self.data_type != 0 && self.data_type != key.data_type {
            return Decision::new(Action::BadArgument);
        }
        let [a, b, c, d, ..] = self.bytes;
        let value = match action {
            Action::SetMode => u32::from(a),
            _ => target_rpm(u32::from_le_bytes([a, b, c, d])),
        };
        // C++ copies this reply out only after a successful fan request.
        out.key = self.key;
        Decision { action, value }
    }

    fn put_ratio(&mut self, reading: u64, scale: u64) {
        self.bytes[..4].copy_from_slice(&ratio_bits(reading, scale).to_le_bytes());
    }

    pub(crate) fn reading(&mut self, action: Action, value: u64, available: bool) {
        match action {
            Action::SocTempFlt | Action::NvmeTempFlt => self.put_ratio(value, 1000),
            Action::SocTempSp78 => {
                let q8 = (value as u32).wrapping_mul(256).wrapping_add(500) / 1000;
                let fixed = q8.min(0x7fff) as u16;
                self.bytes[..2].copy_from_slice(&fixed.to_be_bytes());
            }
            Action::Voltage | Action::Current if available => self.put_ratio(value, 1_000_000),
            Action::Voltage | Action::Current => self.result = KEY_NOT_FOUND,
            _ => {}
        }
    }
}

impl Directory<'_> {
    pub(crate) fn command(&self, input: &Data, out: &mut Data) -> Decision {
        match input.command {
            FROM_INDEX => {
                if let Some(key) = self.by_index(input.index) {
                    out.key = key.code;
                } else {
                    out.result = PAST_END;
                }
                return Decision::new(Action::Done);
            }
            READ | WRITE | INFO => {}
            _ => {
                out.result = KEY_NOT_FOUND;
                return Decision::new(Action::Done);
            }
        }

        let Some(key) = self.by_code(input.key) else {
            out.result = KEY_NOT_FOUND;
            return Decision::new(Action::Done);
        };
        if input.command == WRITE {
            return input.write_request(key, out);
        }
        out.key = key.code;
        out.size = key.size;
        out.data_type = key.data_type;
        out.attributes = attributes(key.kind, self.fan);
        if input.command == INFO {
            return Decision::new(Action::Done);
        }
        match key.kind {
            Kind::KeyCount => out.bytes[..4].copy_from_slice(&self.count().to_be_bytes()),
            Kind::SocTempFlt => return Decision::new(Action::SocTempFlt),
            Kind::SocTempSp78 => return Decision::new(Action::SocTempSp78),
            Kind::NvmeTempFlt => return Decision::new(Action::NvmeTempFlt),
            Kind::VddCoreVolt => return Decision::new(Action::Voltage),
            Kind::VddCoreCurr => return Decision::new(Action::Current),
            Kind::FanNum => out.bytes[0] = self.fan.active.into(),
            Kind::FanMode => out.bytes[0] = self.fan.manual.into(),
            Kind::FanActualRpm => out.put_ratio(self.fan.tach_rpm.into(), 1),
            Kind::FanTargetRpm => out.put_ratio(self.fan.requested_rpm.into(), 1),
        }
        Decision::new(Action::Done)
    }
}
