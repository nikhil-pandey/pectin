//! Playback policy from drivers/audio/hdmi_audio_format.hpp.
//! See Project Malum (https://github.com/Cam396/ProjectMalum/commit/bf11e5c)
//! and Linux (https://github.com/raspberrypi/linux/blob/ba32401d1a428be5a16e4900d03ec8334f8e5a42/drivers/gpu/drm/vc4/vc4_hdmi.c).
#![forbid(unsafe_code)]

use crate::sink::{BITS, CHANNELS, LpcmRates};

/// Generated at compile time alongside the display clock checks.
#[repr(C)]
pub struct PcmRate {
    pub hz: u32,
    pub mai_divider: u32,
    pub cta_bit: u8,
    pub mai_code: u8,
    pub iec_code: u8,
    pub n: u32,
}

pub type Rates = [PcmRate; 7];

#[repr(C)]
#[derive(Default)]
pub struct StreamFormat {
    pub hz: u32,
    pub channels: u8,
    pub bits: u8,
}

pub fn supported_format(table: &Rates, sink: LpcmRates, format: StreamFormat) -> Option<&PcmRate> {
    if format.hz == 0 {
        return None;
    }
    let row = CHANNELS
        .iter()
        .position(|&channels| channels == format.channels)?;
    let column = BITS.iter().position(|&bits| bits == format.bits)?;
    let mask = sink.rates[row][column];
    table
        .iter()
        .find(|rate| mask & rate.cta_bit != 0 && rate.hz == format.hz)
}

pub fn default_format(table: &Rates, sink: LpcmRates) -> StreamFormat {
    // Prefer the first stereo rate, then its highest advertised sample width.
    for rate in table {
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

pub fn fitting_rates(table: &Rates, mut sink: LpcmRates, packets: u32) -> LpcmRates {
    for (row, channels) in sink.rates.iter_mut().zip(CHANNELS) {
        for rate in table {
            if !fits_link(u32::from(channels), rate.hz, packets) {
                for mask in &mut *row {
                    *mask &= !rate.cta_bit;
                }
            }
        }
    }
    sink
}
