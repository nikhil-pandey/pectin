// SPDX-License-Identifier: MIT
//! Fixed-point controls and conversion from drivers/audio/volume.hpp and
//! the clipping loop in drivers/audio/hdmi_audio_iokit.cpp.
//! See Project Malum (https://github.com/Cam396/ProjectMalum/commit/b65450c).
#![forbid(unsafe_code)]

const MAX_LEVEL: i32 = 127;
const UNITY: u32 = 1 << 16;
const RAMP_STEP: u32 = UNITY / 256;

/// Advance the ramp once per frame. Fill the HDMI samples in macOS
/// channel order while writing the corresponding high-aligned PCM values.
pub fn clip(
    channels: u32,
    depth: u8,
    applied: u32,
    target: u32,
    samples: &mut [i32; 8],
    mut read: impl FnMut(usize) -> u32,
    mut write: impl FnMut(usize, i32),
) -> u32 {
    let gain = approach(applied, target);
    let bits = u32::from(depth);
    for (channel, output) in samples.iter_mut().take(channels as usize).enumerate() {
        let sample = to_pcm(read(channel), gain, bits);
        *output = sample << (24 - bits);
        let pcm = if bits == 16 {
            sample
        } else {
            sample << (32 - bits)
        };
        write(channel, pcm);
    }
    gain
}

pub fn gain(level: i32) -> u32 {
    if level <= 0 {
        return 0;
    }
    const HALF_DECIBEL: u64 = 4_054_710_589; // 10^(-0.5/20) in Q32.
    let mut value = 1u64 << 32;
    for _ in level..MAX_LEVEL {
        value = (value * HALF_DECIBEL) >> 32;
    }
    ((value + (1 << 15)) >> 16) as u32
}

fn approach(from: u32, to: u32) -> u32 {
    if from < to {
        from + (to - from).min(RAMP_STEP)
    } else {
        from - (from - to).min(RAMP_STEP)
    }
}

/// Scale the binary32 significand once in integers. Keep NaNs silent,
/// clamp infinities and round halfway samples away from zero.
fn to_pcm(word: u32, gain: u32, bits: u32) -> i32 {
    let exponent = (word >> 23) & 255;
    let fraction = word & 0x7f_ffff;
    let negative = word >> 31 != 0;
    if gain == 0 || (exponent == 255 && fraction != 0) || !(1..=32).contains(&bits) {
        return 0;
    }
    let limit = (1i64 << (bits - 1)) - i64::from(!negative);
    // 24-bit significand, exponent bias 127, Q16 gain and signed full scale.
    let shift = 127 + 23 + 16 + 1 - (exponent + bits) as i32;
    if shift > 41 {
        return 0;
    }
    let magnitude = if shift > 0 {
        let product = u64::from(0x80_0000 | fraction) * u64::from(gain);
        let rounded = (product + (1 << (shift - 1))) >> shift;
        limit.min(rounded as i64)
    } else {
        limit
    };
    if negative {
        -magnitude as i32
    } else {
        magnitude as i32
    }
}

#[cfg(test)]
mod tests;
