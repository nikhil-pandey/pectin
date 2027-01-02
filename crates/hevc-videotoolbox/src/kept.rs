//! Identify parameter sets and keep the samples needed to restart software decoding.
#![forbid(unsafe_code)]

use crate::ffi::{List, Sample};

pub(super) use crate::sample_abi::MAX_SETS;
pub(super) const LIMIT: usize = 48 << 20;

pub(super) const NONE: u32 = 0;
pub(super) const TRAIL: u32 = 1;
pub(super) const RADL: u32 = 2;
pub(super) const RASL: u32 = 3;
pub(super) const CRA: u32 = 4;
pub(super) const START: u32 = 5;

const _: () = {
    assert!(NONE == 0 && TRAIL == 1 && RADL == 2);
    assert!(RASL == 3 && CRA == 4 && START == 5);
};

#[derive(Default)]
struct Bits<'a> {
    data: &'a [u8],
    zeros: u32,
    byte: u8,
    left: u8,
}

impl Bits<'_> {
    fn bit(&mut self) -> u32 {
        if self.left == 0 {
            // Remove emulation prevention bytes. Short parameter sets read as zero.
            if self.zeros >= 2
                && let [3, rest @ ..] = self.data
            {
                self.data = rest;
                self.zeros = 0;
            }
            self.byte = self.data.split_off_first().copied().unwrap_or(0);
            self.zeros = if self.byte == 0 { self.zeros + 1 } else { 0 };
            self.left = 8;
        }
        self.left -= 1;
        u32::from(self.byte >> self.left & 1)
    }

    fn read(&mut self, count: u32) -> u32 {
        (0..count).fold(0, |value, _| value << 1 | self.bit())
    }

    fn skip(&mut self, count: u32) {
        for _ in 0..count {
            self.bit();
        }
    }

    fn golomb(&mut self) -> u32 {
        let mut n = 0;
        while n < 16 && self.bit() == 0 {
            n += 1;
        }
        (1 << n) - 1 + self.read(n)
    }
}

pub(super) fn identify(nal: &[u8]) -> Option<(u16, u32)> {
    let [first, _, data @ ..] = nal else {
        return None;
    };
    if data.is_empty() {
        return None;
    }
    let mut bits = Bits {
        data,
        ..Bits::default()
    };
    let kind = (first >> 1) & 63;
    let mut layers = 1;
    let id = match kind {
        32 => bits.read(4),
        34 => bits.golomb(),
        33 => {
            bits.skip(4);
            let more = bits.read(3);
            layers += more;
            bits.skip(1 + 96); // Temporal nesting, general profile and level.
            if more != 0 {
                let mut extra = 0;
                for _ in 0..more {
                    extra += bits.bit() * 88 + bits.bit() * 8;
                }
                bits.skip((8 - more) * 2 + extra);
            }
            bits.golomb()
        }
        _ => return None,
    };
    Some((u16::from(kind) << 8 | u16::from(id as u8), layers))
}

#[derive(Clone, Copy, Default)]
pub(super) struct Entry<'a> {
    pub key: u16,
    pub nal: &'a [u8],
}

// Merge immutable parameter sets in key order. A duplicate preserves the original
// allocation, since the engine uses pointer identity to decide when to reopen a session.
pub(super) fn update<'a>(
    entries: &mut [Entry<'a>; MAX_SETS],
    mut incoming: Entry<'a>,
) -> Result<bool, ()> {
    for slot in entries {
        if slot.nal.is_empty() {
            *slot = incoming;
            return Ok(true);
        }
        if slot.key == incoming.key {
            if slot.nal == incoming.nal {
                return Ok(false);
            }
            *slot = incoming;
            return Ok(true);
        }
        if slot.key > incoming.key {
            core::mem::swap(slot, &mut incoming);
        }
    }
    Err(())
}

/// Leave the cursor after the prefix on an invalid payload, before it on a short prefix.
pub(super) fn next<'a>(
    data: &'a [u8],
    length: u32,
    at: &mut usize,
) -> Result<Option<&'a [u8]>, ()> {
    if *at == data.len() {
        return Ok(None);
    }
    let tail = data.get(*at..).ok_or(())?;
    let (prefix, payload) = tail.split_at_checked(length as usize).ok_or(())?;
    *at += prefix.len();
    let n = prefix
        .iter()
        .fold(0_usize, |n, &byte| n << 8 | usize::from(byte));
    if n < 2 {
        return Err(());
    }
    let nal = payload.get(..n).ok_or(())?;
    *at += n;
    Ok(Some(nal))
}

#[derive(Default)]
pub(super) struct Flags {
    pub kind: u32,
    pub broken: bool,
    pub disposable: bool,
    pub temporal: u32,
    pub joins: bool,
}

pub(super) fn inspect(data: &[u8], length: u32) -> Flags {
    let mut flags = Flags::default();
    let mut at = 0;
    let mut strange = false;
    loop {
        let (first, second) = match next(data, length, &mut at) {
            Ok(Some(&[first, second, ..])) => (first, second),
            Ok(None) => break,
            _ => {
                flags.broken = true;
                break;
            }
        };
        let kind = u32::from(first >> 1 & 63);
        strange |= !(32..=40).contains(&kind);
        if kind > 31 || flags.kind != NONE || first & 1 != 0 || second >> 3 != 0 {
            continue;
        }
        flags.kind = match kind {
            21 => CRA,
            16..=23 => START,
            8 | 9 => RASL,
            6 | 7 => RADL,
            _ => TRAIL,
        };
        flags.disposable = kind < 16 && kind & 1 == 0;
        flags.temporal = u32::from(second & 7).wrapping_sub(1);
        flags.joins = (2..=5).contains(&kind);
    }
    flags.broken |= strange && flags.kind == NONE;
    flags
}

pub(super) fn add(list: &mut List, sample: Sample) {
    let kind = sample.kind();
    if kind == NONE {
        return;
    }
    if sample.reset() || kind == START {
        list.clear(false);
    } else if kind == TRAIL || kind == CRA {
        // Leading pictures of a CRA still need the preceding key picture.
        list.drop_before_cra();
    }
    if kind == CRA || kind == START {
        list.lost = false;
    } else if list.is_empty() || list.lost {
        return;
    }
    list.push(sample, kind == CRA);
    if list.bytes > LIMIT {
        list.drop_before_cra();
    }
    if list.bytes > LIMIT {
        list.clear(true);
    }
}
