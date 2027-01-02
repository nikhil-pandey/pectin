//! Playback policy from drivers/audio/{hdmi_audio_format.hpp,hdmi_audio_bcm2712.cpp,hdmi_audio_iokit.cpp}
//! and clock recovery from drivers/display/hdmi_packets.hpp.
//! See Project Malum (https://github.com/Cam396/ProjectMalum/commit/bf11e5c)
//! and Linux (https://github.com/raspberrypi/linux/blob/ba32401d1a428be5a16e4900d03ec8334f8e5a42/drivers/gpu/drm/vc4/vc4_hdmi.c).
#![forbid(unsafe_code)]

use crate::hdmi::clock::{MAX_PIXEL_HZ, MIN_PIXEL_HZ};
use crate::sink::{BITS, CHANNELS, LpcmRates};
use crate::transport::RING_FRAMES;
use core::mem::MaybeUninit;

// The seven entries follow hdmi_audio_format.hpp in preference order. The
// compile-time checks below retain the slot workload’s independent dividers.
pub struct PcmRate {
    pub hz: u32,
    pub mai_divider: u32,
    pub cta_bit: u8,
    pub mai_code: u8,
    pub iec_code: u8,
    pub n: u32,
}

const fn pcm_rate(hz: u32, cta_bit: u8, mai_code: u8, iec_code: u8, n: u32) -> PcmRate {
    // MAI encodes the reduced DVP clock / sample rate as N : (M - 1).
    const DVP_HZ: u32 = 108_000_000;
    let (mut a, mut b) = (DVP_HZ, hz);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    let numerator = DVP_HZ / a;
    let denominator = hz / a;
    assert!(numerator <= u32::MAX >> 8 && denominator > 0 && denominator <= 256);
    assert!(cta_bit & 0x7f != 0 && iec_code <= 15 && valid_n(hz, n));
    PcmRate {
        hz,
        mai_divider: (numerator << 8) | (denominator - 1),
        cta_bit,
        mai_code,
        iec_code,
        n,
    }
}

const RATES: [PcmRate; 7] = [
    pcm_rate(48_000, 4, 9, 2, 6144),
    pcm_rate(44_100, 2, 8, 0, 6272),
    pcm_rate(32_000, 1, 7, 3, 4096),
    pcm_rate(96_000, 16, 12, 10, 12288),
    pcm_rate(88_200, 8, 11, 8, 12544),
    pcm_rate(192_000, 64, 15, 14, 24576),
    pcm_rate(176_400, 32, 14, 12, 25088),
];

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct StreamFormat {
    pub hz: u32,
    pub channels: u8,
    pub bits: u8,
}

// IOAudioTypes.h on Darwin ARM64. The driver tag is zero on output and
// ignored on input, even when the caller hasn't set it.
#[repr(C)]
pub struct AudioFormat {
    pub channels: u32,
    pub format: u32,
    pub representation: u32,
    pub depth: u8,
    pub width: u8,
    pub alignment: u8,
    pub byte_order: u8,
    pub mixable: u8,
    pub driver_tag: MaybeUninit<u32>,
}

#[repr(C)]
pub struct SampleRate {
    pub whole: u32,
    pub fraction: u32,
}

#[repr(C)]
pub struct Available {
    pub format: AudioFormat,
    pub rate: SampleRate,
}

#[repr(C)]
pub struct Speakers {
    pub channels: u32,
    pub labels: [u8; 8],
}

/// From hdmi_audio_iokit.cpp at aef3f12e. Resume the channel, depth and rate
/// traversal from the next index after each synchronous IOAudioFamily call.
/// Read the live masks again for the speaker layout after the final scan.
pub fn publish_formats(rates: impl Fn() -> LpcmRates, mut add: impl FnMut(&Available)) -> Speakers {
    let mut cursor = 0;
    while let Some((next, available)) = next_format(rates(), cursor) {
        add(&available);
        cursor = next;
    }
    Speakers {
        channels: speaker_channels(rates()),
        // IOAudioTypes.h numbering for the stereo, 5.1 and 7.1 prefixes.
        labels: [1, 2, 3, 4, 5, 6, 33, 34],
    }
}

fn next_format(sink: LpcmRates, start: u32) -> Option<(u32, Available)> {
    let entries = CHANNELS.len() * BITS.len() * RATES.len();
    for index in start as usize..entries {
        let rate = &RATES[index % RATES.len()];
        let layout = index / RATES.len();
        let row = layout / BITS.len();
        let column = layout % BITS.len();
        if sink.rates[row][column] & rate.cta_bit == 0 {
            continue;
        }
        let stream = StreamFormat {
            hz: rate.hz,
            channels: CHANNELS[row],
            bits: BITS[column],
        };
        let available = Available {
            format: AudioFormat::new(stream),
            rate: SampleRate {
                whole: rate.hz,
                fraction: 0,
            },
        };
        return Some((index as u32 + 1, available));
    }
    None
}

impl AudioFormat {
    pub fn new(stream: StreamFormat) -> Self {
        Self {
            channels: u32::from(stream.channels),
            format: u32::from_be_bytes(*b"lpcm"),
            representation: u32::from_be_bytes(*b"sint"),
            depth: stream.bits,
            // Samples of 20 and 24 bits fill the high bits of a 32-bit word.
            width: if stream.bits == 16 { 16 } else { 32 },
            alignment: 1,
            byte_order: 1,
            mixable: 1,
            driver_tag: MaybeUninit::new(0),
        }
    }

    fn matches(&self, stream: StreamFormat) -> bool {
        let expected = Self::new(stream);
        self.channels == expected.channels
            && self.format == expected.format
            && self.representation == expected.representation
            && self.depth == expected.depth
            && self.width == expected.width
            && self.alignment == expected.alignment
            && self.byte_order == expected.byte_order
            && self.mixable == expected.mixable
    }

    pub fn valid_buffer(&self, stream: StreamFormat, first: u32, count: u32) -> bool {
        self.matches(stream) && first < RING_FRAMES && count <= RING_FRAMES - first
    }
}

fn requested_format(
    sink: LpcmRates,
    mut next: StreamFormat,
    format: Option<&AudioFormat>,
    rate: Option<&SampleRate>,
) -> Option<StreamFormat> {
    if let Some(format) = format {
        next.channels = format.channels as u8;
        next.bits = format.depth;
        // Compare the original 32-bit count, including any truncated bits.
        if !format.matches(next) {
            return None;
        }
    }
    if let Some(rate) = rate {
        if rate.fraction != 0 {
            return None;
        }
        next.hz = rate.whole;
    }
    supported_format(sink, next)?;
    Some(next)
}

#[repr(u8)]
pub enum Change {
    Unsupported,
    Unchanged,
    Busy,
    Apply,
}

pub fn change(
    sink: LpcmRates,
    current: &mut StreamFormat,
    format: Option<&AudioFormat>,
    rate: Option<&SampleRate>,
    timer_armed: bool,
) -> Change {
    let Some(next) = requested_format(sink, *current, format, rate) else {
        return Change::Unsupported;
    };
    // IOAudioFamily must pause playback only for an actual format change.
    if next == *current {
        Change::Unchanged
    } else if timer_armed {
        Change::Busy
    } else {
        *current = next;
        Change::Apply
    }
}

fn speaker_channels(sink: LpcmRates) -> u32 {
    let mut speakers = 2;
    for (masks, channels) in sink.rates.iter().zip(CHANNELS) {
        if masks.iter().any(|&mask| mask != 0) {
            speakers = u32::from(channels);
        }
    }
    speakers
}

#[repr(C)]
#[derive(Default)]
pub struct StreamWords {
    pub run: u32,
    pub config: u32,
    pub mapping: u32,
    pub packet: u32,
    pub recovery_n: u32,
    pub cts: u32,
}

const MAX_FIELD: u32 = (1 << 20) - 1;

const fn valid_n(sample_hz: u32, n: u32) -> bool {
    matches!(
        sample_hz,
        32_000 | 44_100 | 48_000 | 88_200 | 96_000 | 176_400 | 192_000
    ) && n <= MAX_FIELD
        && 300 * n <= 128 * sample_hz
        && 128 * sample_hz <= 1500 * n
}

const fn nearest_cts(tmds_hz: u32, sample_hz: u32, n: u32) -> Option<u32> {
    if tmds_hz < MIN_PIXEL_HZ || tmds_hz > MAX_PIXEL_HZ || !valid_n(sample_hz, n) {
        return None;
    }
    let numerator = tmds_hz as u64 * n as u64;
    let denominator = 128 * sample_hz as u64;
    // Reject an out-of-range exact value before rounding ties upward.
    if numerator > MAX_FIELD as u64 * denominator {
        return None;
    }
    Some(((numerator + denominator / 2) / denominator) as u32)
}

const START_RECOVERY: u32 = 1 << 24;

// Preserve the clock checks from hdmi_audio_bcm2712.cpp and the independent
// register values in tests/drivers/hdmi_audio_slot_test.cpp.
const _: () = {
    assert!(START_RECOVERY & MAX_FIELD == 0);
    let clocks = [25_000_000, 25_200_000, 148_500_000, 600_000_000];
    let expected = [
        (48_000, 0x0008_ca00),
        (44_100, 0x01d4_c030),
        (32_000, 0x000d_2f00),
        (96_000, 0x0004_6500),
        (88_200, 0x00ea_6030),
        (192_000, 0x0004_6501),
        (176_400, 0x0075_3030),
    ];
    assert!(RATES.len() == expected.len());
    let mut i = 0;
    while i < RATES.len() {
        let rate = &RATES[i];
        assert!(rate.hz == expected[i].0 && rate.mai_divider == expected[i].1);
        let mut j = 0;
        while j < clocks.len() {
            let link = clocks[j];
            let Some(cts) = nearest_cts(link, rate.hz, rate.n) else {
                panic!("invalid HDMI clock recovery");
            };
            assert!(cts > 0 && cts <= MAX_FIELD);
            let clock = link as u64 * rate.n as u64;
            let step = 128 * rate.hz as u64;
            let target = step * cts as u64;
            assert!(target - step / 2 <= clock && clock < target + step / 2);
            j += 1;
        }
        i += 1;
    }
};

const fn mai_running(channels: u32) -> u32 {
    const WHOLE_SAMPLE: u32 = 1 << 12;
    const CHANNEL_ALIGNMENT: u32 = 1 << 13;
    const ENABLE: u32 = 1 << 3;
    WHOLE_SAMPLE | CHANNEL_ALIGNMENT | (channels << 4) | ENABLE
}

// Each nibble routes a sample to the slot with the same number.
const fn channel_map(channels: u32) -> u32 {
    0x7654_3210 & (u32::MAX >> (32 - 4 * channels))
}

pub fn stream_words(tmds_hz: u32, sample_hz: u32, n: u32, channels: u32) -> Option<StreamWords> {
    let cts = nearest_cts(tmds_hz, sample_hz, n)?;
    if !(1..=8).contains(&channels) {
        return None;
    }
    let mask = (1 << channels) - 1;
    Some(StreamWords {
        run: mai_running(channels),
        config: 0x0c00_0000 | mask,
        mapping: channel_map(channels),
        packet: 0x2100_2000 | mask,
        recovery_n: START_RECOVERY | n,
        cts,
    })
}

// The MAI control and identity maps from tests/drivers/hdmi_audio_slot_test.cpp.
const _: () = {
    assert!(mai_running(2) == 0x3028);
    assert!(mai_running(6) == 0x3068);
    assert!(mai_running(8) == 0x3088);
    assert!(channel_map(2) == 0x10);
    assert!(channel_map(6) == 0x0054_3210);
    assert!(channel_map(8) == 0x7654_3210);
};

pub fn supported_format(sink: LpcmRates, format: StreamFormat) -> Option<&'static PcmRate> {
    if format.hz == 0 {
        return None;
    }
    let row = CHANNELS
        .iter()
        .position(|&channels| channels == format.channels)?;
    let column = BITS.iter().position(|&bits| bits == format.bits)?;
    let mask = sink.rates[row][column];
    RATES
        .iter()
        .find(|rate| mask & rate.cta_bit != 0 && rate.hz == format.hz)
}

pub fn default_format(sink: LpcmRates) -> StreamFormat {
    // Prefer the first stereo rate, then its highest advertised sample width.
    for rate in &RATES {
        for column in (0..BITS.len()).rev() {
            if sink.rates[0][column] & rate.cta_bit != 0 {
                return StreamFormat {
                    hz: rate.hz,
                    channels: 2,
                    bits: BITS[column],
                };
            }
        }
    }
    StreamFormat::default()
}

pub fn packets_per_second(tmds: u32, horizontal_a: u32, horizontal_b: u32, depth: u32) -> u32 {
    // Deep color stretches the active and blank intervals in TMDS clocks.
    let scale = (depth & 15).max(4);
    let active = (horizontal_a & 0x3fff) * scale / 4;
    let blank =
        ((horizontal_a >> 16 & 0x1fff) + (horizontal_b & 0x7ff) + (horizontal_b >> 16 & 0x7ff))
            * scale
            / 4;
    const OVERHEAD: u32 = 58 + 12 + 4; // HDCP, preamble and guard band.
    if active == 0 || blank < OVERHEAD {
        return 0;
    }
    (blank - OVERHEAD) / 32 * (tmds / (active + blank))
}

pub fn fits_link(channels: u32, hz: u32, packets: u32) -> bool {
    // Stereo shares one packet between four frames. Surround needs one
    // packet per frame, plus up to 1500 per second for clock regeneration.
    channels == 2 || hz.wrapping_add(1500) <= packets
}

// Filter the caller's snapshot in place. Returning this nine-byte record
// through a second Rust call can pull a freestanding memcpy into the driver.
pub fn filter_rates(sink: &mut LpcmRates, packets: u32) {
    for (row, channels) in sink.rates.iter_mut().zip(CHANNELS) {
        for rate in &RATES {
            if !fits_link(u32::from(channels), rate.hz, packets) {
                for mask in &mut *row {
                    *mask &= !rate.cta_bit;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
