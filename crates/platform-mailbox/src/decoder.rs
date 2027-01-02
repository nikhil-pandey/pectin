//! HEVC and the camera ISP share an IOMMU. The ISP must be idle during
//! decode, but both clocks must run for register reads. Firmware can leave
//! either clock off. The decoder claims both once per boot. A failed vote leaves
//! the claim in place. Never retry or turn either clock off here.
#![forbid(unsafe_code)]

use core::sync::atomic::{AtomicBool, Ordering::Acquire};
use pectin_platform_mailbox_channel::{Channel, Mailbox, Reply};

const ISP: u32 = 7;
const HEVC: u32 = 11;
const STATE: u32 = 0x30001;
const RATE: u32 = 0x30002;
const MAX_RATE: u32 = 0x30004;
const TEMPERATURE: u32 = 0x30006;
const THROTTLED: u32 = 0x30046;
const MEASURE: u32 = 0x30080;
const SET_STATE: u32 = 0x38001;
const SET_RATE: u32 = 0x38002;
const REPLY: u32 = 0x8000_0000;
const ONE_WORD: u32 = REPLY | 4;
const TWO_WORDS: u32 = REPLY | 8;

pub(crate) fn owned(channel: &Channel) -> bool {
    let revision = channel.revision();
    let bcm2712 = revision & (1 << 23) != 0 && ((revision >> 12) & 15) == 4;
    channel.ready() && bcm2712 && channel.decoder_claimed()
}

pub(crate) fn live(channel: &Channel) -> bool {
    owned(channel) && !channel.thermal_throttled().load(Acquire)
}

// Preserve the result numbers and partial observations in the native log.
#[repr(u32)]
enum Outcome {
    Ok = 0,
    HealthReply,
    HealthUnsafe,
    InitialState,
    EnableReply,
    EnabledState,
    MeasureReply,
    MeasureValue,
    FinalState,
    ThermalChanged,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Report {
    pub clock: u32,
    pub result: u32,
    pub initial: u32,
    pub enabled: u32,
    pub last: u32,
    pub initial_rate: u32,
    pub last_rate: u32,
    pub measured: u32,
}

fn health(channel: &Channel, id: u32) -> Option<(u32, u32, u32)> {
    // GET_THROTTLED takes one zero word to preserve the sticky bits.
    #[rustfmt::skip]
    let mut words = [
        68, 0,
        TEMPERATURE, 8, 4, 0, 0,
        THROTTLED, 4, 4, 0,
        MAX_RATE, 8, 4, id, 0,
        0,
    ];
    if !matches!(channel.exchange(&mut words), Reply::Received) {
        return None;
    }
    #[rustfmt::skip]
    let [
        68, REPLY,
        TEMPERATURE, 8, TWO_WORDS, 0, temperature,
        THROTTLED, 4, ONE_WORD, throttle,
        MAX_RATE, 8, TWO_WORDS, clock, maximum,
        0,
    ] = words else {
        return None;
    };
    (clock == id && maximum != 0).then_some((temperature, throttle, maximum))
}

fn state_rate(channel: &Channel, id: u32) -> Option<(u32, u32)> {
    // Firmware can still return a rate when a clock is off.
    let mut words = [52, 0, STATE, 8, 4, id, 0, RATE, 8, 4, id, 0, 0];
    if !matches!(channel.exchange(&mut words), Reply::Received) {
        return None;
    }
    #[rustfmt::skip]
    let [
        52, REPLY,
        STATE, 8, TWO_WORDS, first, state,
        RATE, 8, TWO_WORDS, second, rate,
        0,
    ] = words else {
        return None;
    };
    (first == id && second == id && state <= 1 && rate != 0).then_some((state, rate))
}

fn enable(channel: &Channel, id: u32) -> bool {
    let mut words = [32, 0, SET_STATE, 8, 8, id, 1, 0];
    channel.vote_decoder_clock(&mut words, || true)
        && matches!(words, [32, REPLY, SET_STATE, 8, TWO_WORDS, clock, 1, 0] if clock == id)
}

fn request_rate(channel: &Channel, id: u32, rate: u32, thermal: &AtomicBool) -> bool {
    // The request has room for three words, but only the first two are
    // part of the reply. Recheck the thermal limit under the mailbox lock.
    let mut words = [36, 0, SET_RATE, 12, 0, id, rate, 0, 0];
    channel.vote_decoder_clock(&mut words, || !thermal.load(Acquire))
        && matches!(words, [36, REPLY, SET_RATE, 12, TWO_WORDS, clock, value, _, 0]
            if clock == id && value == rate)
}

fn frequency(mut text: impl Iterator<Item = u8>) -> Option<u32> {
    for &byte in b"frequency(0)=" {
        if text.next()? != byte {
            return None;
        }
    }
    let mut value = 0_u32;
    let mut digits = 0;
    let mut byte = text.next()?;
    while byte.is_ascii_digit() {
        digits += 1;
        if digits > 10 {
            return None;
        }
        value = value.checked_mul(10)?.checked_add((byte - b'0').into())?;
        byte = text.next()?;
    }
    if byte == b'\r' {
        byte = text.next()?;
    }
    if byte == b'\n' {
        byte = text.next()?;
    }
    (digits != 0 && byte == 0).then_some(value)
}

// Keep the 1 KiB command buffer out of the caller's kernel stack frame.
#[inline(never)]
fn measure(channel: &Channel, id: u32) -> Option<u32> {
    const WORDS: usize = 7 + 1024 / 4;
    const BYTES: u32 = WORDS as u32 * 4;
    const CAPACITY: u32 = 4 + 1024;
    let mut words = [0_u32; WORDS];
    words[0] = BYTES;
    words[2] = MEASURE;
    words[3] = CAPACITY;
    // Pack "measure_clock isp" or "measure_clock hevc" as little-endian
    // words. A bulk byte copy pulls in a memcpy that clobbers XNU’s x18.
    words[6] = u32::from_le_bytes(*b"meas");
    words[7] = u32::from_le_bytes(*b"ure_");
    words[8] = u32::from_le_bytes(*b"cloc");
    let (start, end) = if id == ISP {
        (*b"k is", *b"p\0\0\0")
    } else {
        (*b"k he", *b"vc\0\0")
    };
    words[9] = u32::from_le_bytes(start);
    words[10] = u32::from_le_bytes(end);
    if !matches!(channel.exchange(&mut words), Reply::Received) {
        return None;
    }
    let [BYTES, REPLY, MEASURE, CAPACITY, flags, 0, .., 0] = words else {
        return None;
    };
    let size = flags & !REPLY;
    if flags & REPLY == 0 || size <= 4 || size > CAPACITY {
        return None;
    }
    // The first word contains command status. Require a terminator inside
    // the reported text span, even when the rest of the DMA frame is zero.
    frequency(
        words[6..]
            .iter()
            .flat_map(|word| word.to_le_bytes())
            .take(size as usize - 4),
    )
}

impl Report {
    fn vote(&mut self, channel: &Channel, thermal: &AtomicBool) -> Outcome {
        let id = self.clock;
        let Some((temperature, throttle, maximum)) = health(channel, id) else {
            return Outcome::HealthReply;
        };
        if temperature == 0
            || temperature >= 75_000
            || throttle & 0xffff != 0
            || thermal.load(Acquire)
        {
            return Outcome::HealthUnsafe;
        }
        let Some((state, initial)) = state_rate(channel, id) else {
            return Outcome::InitialState;
        };
        self.initial = state;
        self.initial_rate = initial;
        if initial > maximum || (id == HEVC && (maximum != 910_000_000 || initial != 500_000_000)) {
            return Outcome::InitialState;
        }

        // The decoder needs its full rate. The ISP keeps the one it has.
        // Firmware requires a rate request before it counts a clock as on.
        let rate = if id == HEVC { maximum } else { initial };
        if !request_rate(channel, id, rate, thermal) || (state == 0 && !enable(channel, id)) {
            return Outcome::EnableReply;
        }
        let Some((enabled, current)) = state_rate(channel, id) else {
            return Outcome::EnabledState;
        };
        self.enabled = enabled;
        if enabled == 0 || current != rate {
            return Outcome::EnabledState;
        }
        let Some(hz) = measure(channel, id) else {
            return Outcome::MeasureReply;
        };
        self.measured = hz;
        if hz == 0 {
            return Outcome::MeasureValue;
        }
        let Some((last, final_rate)) = state_rate(channel, id) else {
            return Outcome::FinalState;
        };
        self.last = last;
        self.last_rate = final_rate;
        if last == 0 || final_rate != current {
            return Outcome::FinalState;
        }
        if thermal.load(Acquire) {
            return Outcome::ThermalChanged;
        }
        Outcome::Ok
    }
}

pub(crate) fn hold(channel: &Channel, thermal: &AtomicBool, mut log: impl FnMut(&Report)) -> bool {
    for clock in [HEVC, ISP] {
        let mut report = Report {
            clock,
            ..Report::default()
        };
        report.result = report.vote(channel, thermal) as u32;
        log(&report);
        if report.result != Outcome::Ok as u32 {
            return false;
        }
    }
    true
}
