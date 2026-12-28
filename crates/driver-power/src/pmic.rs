//! VideoCore pmic_read_adc channels, identified by label and unit in any order.

#![forbid(unsafe_code)]

const MICRO: u64 = 1_000_000;

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Reading {
    pub(crate) uv: u32,
    pub(crate) ua: u32,
    pub(crate) voltage: bool,
    pub(crate) current: bool,
}

impl Reading {
    pub(crate) fn paired(self) -> bool {
        self.voltage && self.current
    }

    pub(crate) fn microwatts(self) -> u64 {
        u64::from(self.uv) * u64::from(self.ua) / MICRO
    }
}

fn skip_space(mut bytes: &[u8]) -> &[u8] {
    while let [b' ' | b'\t', rest @ ..] = bytes {
        bytes = rest;
    }
    bytes
}

// Compare one byte at a time so a variable-length rail name needs no kernel memcmp.
fn after_label<'a>(line: &'a [u8], rail: &[u8], unit: u8) -> Option<&'a [u8]> {
    let mut bytes = skip_space(line);
    for expected in rail {
        let (actual, rest) = bytes.split_first()?;
        if actual != expected {
            return None;
        }
        bytes = rest;
    }
    match bytes {
        [b'_', found, b' ' | b'\t', rest @ ..] if *found == unit => Some(skip_space(rest)),
        _ => None,
    }
}

// Require a complete reading, including its suffix, in the fixed-size mailbox reply.
fn parse_value(bytes: &[u8], unit: u8) -> Option<u32> {
    let mut bytes = if unit == b'V' {
        bytes.strip_prefix(b"volt(")?
    } else {
        bytes.strip_prefix(b"current(")?
    };
    if !bytes.first()?.is_ascii_digit() {
        return None;
    }
    while let [b'0'..=b'9', rest @ ..] = bytes {
        bytes = rest;
    }
    bytes = bytes.strip_prefix(b")=")?;
    if !bytes.first()?.is_ascii_digit() {
        return None;
    }

    let mut value = 0_u64;
    while let [digit @ b'0'..=b'9', rest @ ..] = bytes {
        value = value * 10 + u64::from(digit - b'0');
        if value > u64::from(u32::MAX) / MICRO {
            return None;
        }
        bytes = rest;
    }
    value *= MICRO;
    if let [b'.', fraction @ ..] = bytes {
        if !fraction.first()?.is_ascii_digit() {
            return None;
        }
        bytes = fraction;
        // Digits beyond six places are consumed but contribute no micro-units.
        let mut scale = MICRO;
        while let [digit @ b'0'..=b'9', rest @ ..] = bytes {
            scale /= 10;
            value += u64::from(digit - b'0') * scale;
            bytes = rest;
        }
    }
    let (suffix, tail) = bytes.split_first()?;
    if *suffix != unit || !tail.iter().all(|byte| matches!(byte, b' ' | b'\t' | b'\r')) {
        return None;
    }
    u32::try_from(value).ok()
}

fn channel(text: &[u8], rail: &[u8], unit: u8) -> Option<u32> {
    // A malformed first match invalidates this channel even if a later one is valid.
    let bytes = text
        .split(|byte| *byte == b'\n')
        .find_map(|line| after_label(line, rail, unit))?;
    parse_value(bytes, unit)
}

pub(crate) fn read(text: &[u8], rail: &[u8]) -> Reading {
    let voltage = channel(text, rail, b'V');
    let current = channel(text, rail, b'A');
    Reading {
        uv: voltage.unwrap_or_default(),
        ua: current.unwrap_or_default(),
        voltage: voltage.is_some(),
        current: current.is_some(),
    }
}
