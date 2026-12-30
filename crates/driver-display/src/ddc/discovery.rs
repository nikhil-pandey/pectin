//! Stable EDID reads and segment retries from vc_mailbox.cpp and
//! drivers/display/record_pair.hpp at 44f1d536.
#![forbid(unsafe_code)]

use super::{Bus, COMMAND, read};
use crate::modes::edid::{EdidMode, valid};
use core::mem::MaybeUninit;

const CONTROL: u32 = 0x28;
const FORMAT: u32 = 0x50;
const MAX_ATTEMPTS: u32 = 3;
const BUDGET_US: u64 = 500_000;

type Block = [u8; 128];
pub type Record = [Block; 2];
pub type Extensions = [[MaybeUninit<u8>; 128]; 2];

#[repr(C)]
#[derive(Default)]
pub struct Failure {
    pub control: u32,
    pub format: u32,
    pub enable: u32,
    pub status: u32,
    pub header: [u8; 8],
    pub read: bool,
    pub changed: bool,
}

pub trait Effects {
    fn sleep(&self, ms: u32);
    fn unstable(&self, port: u32, attempt: u32, changed: bool);
    fn recovered(&self, port: u32, attempt: u32, limit: u32, length: u32, ms: u64);
    fn failed(&self, port: u32, attempts: u32, limit: u32, ms: u64, failure: &Failure);
}

fn transfer_clock(control: u32) -> u32 {
    0x80 | if control & 0x80 != 0 {
        control & 0x30
    } else {
        0
    }
}

fn block(
    bus: &impl Bus,
    base: u32,
    clock: u32,
    status: &mut u32,
    bytes: &mut Block,
    cache: Option<&mut [MaybeUninit<u8>; 128]>,
) -> bool {
    let mut destination = bytes.iter_mut();
    let mut mirror = cache.into_iter().flatten();
    for offset in [0, 32, 64, 96] {
        let result = read(bus, base + offset, clock, |word| {
            for byte in word.to_le_bytes() {
                if let Some(slot) = destination.next() {
                    *slot = byte;
                }
                // The native cache also retains partial reads on failure.
                if let Some(slot) = mirror.next() {
                    slot.write(byte);
                }
            }
        });
        let Some((ok, last)) = result else {
            return false;
        };
        *status = last;
        if !ok {
            return false;
        }
    }
    true
}

struct Attempt<'a, B, E> {
    bus: &'a B,
    effects: &'a E,
    control: u32,
    format: u32,
    enable: u32,
}

impl<B: Bus, E: Effects> Attempt<'_, B, E> {
    fn acquire(&self, output: &mut Record, failure: &mut Failure) -> Option<u32> {
        let [base, extension] = output;
        base.fill(0);
        extension.fill(0);
        let clock = transfer_clock(self.control);
        let mut status = 0;
        let read = block(self.bus, 0, clock, &mut status, base, None);
        if !read || !valid(base, true) {
            failure.control = self.control;
            failure.format = self.format;
            failure.enable = self.enable;
            failure.status = status;
            failure.header.copy_from_slice(&base[..8]);
            failure.read = read;
            self.bus.write(COMMAND, 0);
            return None;
        }

        if base[126] != 0 {
            for retry in 0..2 {
                if block(self.bus, 128, clock, &mut status, extension, None)
                    && valid(extension, false)
                {
                    return Some(256);
                }
                self.bus.write(COMMAND, 0);
                extension.fill(0);
                if retry == 0 {
                    self.effects.sleep(10);
                }
            }
        }
        Some(128)
    }

    fn confirm(
        &self,
        port: u32,
        attempt: u32,
        output: &mut Record,
        failure: &mut Failure,
    ) -> Option<u32> {
        failure.changed = false;
        let first = self.acquire(output, failure);
        if let Some(length) = first {
            // A swap between individually valid blocks must not pair data
            // from different monitors. Repeat on the same port and clock.
            let mut other = [[0; 128]; 2];
            if let Some(confirmed) = self.acquire(&mut other, failure) {
                if length == confirmed
                    && output[0] == other[0]
                    && (length == 128 || output[1] == other[1])
                {
                    return Some(length);
                }
                failure.changed = true;
            }
        }
        for chunk in output {
            chunk.fill(0);
        }
        if first.is_some() {
            self.effects.unstable(port, attempt, failure.changed);
        }
        None
    }
}

pub fn discover(
    ports: [Option<&impl Bus>; 2],
    effects: &impl Effects,
    output: &mut Record,
    mut attempts: Option<&mut u32>,
    publish: impl FnOnce(u32, u32),
) -> bool {
    let Some(clock) = ports[0].or(ports[1]) else {
        return false;
    };
    let start = clock.now();
    let mut failures = [Failure::default(), Failure::default()];
    let mut done = 0;
    for attempt in 1..=MAX_ATTEMPTS {
        done = attempt;
        if let Some(count) = attempts.as_deref_mut() {
            *count = done;
        }
        for (index, (entry, failure)) in ports.iter().zip(&mut failures).enumerate() {
            let Some(&bus) = entry.as_ref() else { continue };
            let port = index as u32;
            let probe = Attempt {
                bus,
                effects,
                control: bus.read(CONTROL),
                format: bus.read(FORMAT),
                enable: bus.read(COMMAND),
            };
            if let Some(length) = probe.confirm(port, attempt, output, failure) {
                publish(port, length);
                if attempt > 1 {
                    let ms = clock.now().wrapping_sub(start) / 1000;
                    effects.recovered(port, attempt, MAX_ATTEMPTS, length, ms);
                }
                return true;
            }
        }
        if attempt < MAX_ATTEMPTS {
            let elapsed = clock.now().wrapping_sub(start);
            let remaining_ms = BUDGET_US.saturating_sub(elapsed) / 1000;
            if remaining_ms < 20 {
                break;
            }
            effects.sleep(remaining_ms.min(150) as u32);
        }
    }

    let ms = clock.now().wrapping_sub(start) / 1000;
    for (index, (entry, failure)) in ports.iter().zip(&failures).enumerate() {
        if entry.is_some() && !failure.changed {
            effects.failed(index as u32, done, MAX_ATTEMPTS, ms, failure);
        }
    }
    false
}

pub fn more(
    bus: &impl Bus,
    count: u32,
    cache: &mut Extensions,
    mode: &mut EdidMode,
    report: impl Fn(u32, u8, u32),
) {
    let clock = transfer_clock(bus.read(CONTROL));
    for (index, slot) in cache.iter_mut().enumerate() {
        let number = index as u32 + 2;
        if number >= count {
            break;
        }
        let mut bytes = [0; 128];
        let mut status = 0;
        let mut kind = 0;
        for _ in 0..2 {
            if block(
                bus,
                number * 128,
                clock,
                &mut status,
                &mut bytes,
                Some(slot),
            ) && bytes[0] != 0
                && valid(&bytes, false)
            {
                // A zero type echoes the base block when the sink ignores the segment.
                kind = bytes[0];
                break;
            }
        }
        report(number, kind, status);
        if kind == 0 {
            return;
        }
        mode.blocks = (number + 1) as u8;
        mode.extension(&bytes, false);
    }
}
