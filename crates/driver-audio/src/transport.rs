// SPDX-License-Identifier: MIT
//! IEC subframes and DMA4 from drivers/audio/{hdmi_audio_format,audio_transport,iec_tags}.hpp
//! and the cursor in hdmi_audio_bcm2712.cpp.
//! See Project Malum (https://github.com/Cam396/ProjectMalum/commit/bf11e5c)
//! and Linux (https://github.com/raspberrypi/linux/blob/ba32401d1a428be5a16e4900d03ec8334f8e5a42/drivers/gpu/drm/vc4/vc4_hdmi.c).
#![forbid(unsafe_code)]

const BLOCK_FRAMES: u32 = 192;
pub const RING_FRAMES: u32 = 64 * BLOCK_FRAMES;

#[repr(C)]
pub struct Subframe {
    pub slot: u32,
    pub word: u32,
}

pub fn word_length(bits: u32) -> u8 {
    match bits {
        24 => 0x0b,
        20 => 0x0a,
        _ => 0x02,
    }
}

pub fn subframe(sample: i32, frame: u32, channel: u32, rate: u8, length: u8) -> Subframe {
    // macOS puts center before LFE. HDMI reverses them.
    let slot = match channel {
        2 | 3 => channel ^ 1,
        _ => channel,
    };
    let index = frame % BLOCK_FRAMES;
    let preamble = match (slot, index) {
        (0, 0) => 8, // B
        (0, _) => 2, // M
        _ => 4,      // W
    };
    let status = match index / 8 {
        0 => 4,
        3 => rate,
        4 => length,
        _ => 0,
    };
    let c = u32::from((status >> (index % 8)) & 1);
    let bits = ((sample as u32 & 0xff_ffff) << 4) | (c << 30);
    let mut parity = bits ^ (bits >> 16);
    parity ^= parity >> 8;
    parity ^= parity >> 4;
    parity ^= parity >> 2;
    parity ^= parity >> 1;
    Subframe {
        slot,
        word: bits | ((parity & 1) << 31) | preamble,
    }
}

pub fn dma_block(
    samples: u64,
    block: u64,
    fifo: u64,
    request: u32,
    bytes: u32,
    interrupt: bool,
) -> Option<[u32; 8]> {
    // The Pi 5 allocation limit is narrower than the DMA4 address
    // fields. The cursor must stay within one 4 GiB window, including its end.
    const LIMIT: u64 = 1 << 36;
    const FIFO_LIMIT: u64 = 1 << 40;
    let bytes = u64::from(bytes);
    if !(1..=31).contains(&request)
        || !(1..=0x3fff_ffff).contains(&bytes)
        || !bytes.is_multiple_of(16)
    {
        return None;
    }
    if samples == 0
        || !samples.is_multiple_of(16)
        || samples > LIMIT - bytes
        || samples >> 32 != (samples + bytes) >> 32
        || block == 0
        || !block.is_multiple_of(32)
        || block > LIMIT - 32
        || fifo == 0
        || !fifo.is_multiple_of(4)
        || fifo > FIFO_LIMIT - 4
    {
        return None;
    }
    if (samples < block + 32 && block < samples + bytes)
        || (samples < fifo + 4 && fifo < samples + bytes)
        || (block < fifo + 4 && fifo < block + 32)
    {
        return None;
    }
    const PACED_WRITE: u32 = 1 << 15;
    const SINGLE_WRITE: u32 = 1 << 2;
    const INCREMENT: u32 = 1 << 12;
    const READ_128: u32 = 2 << 13;
    Some([
        PACED_WRITE | (request << 9) | SINGLE_WRITE | u32::from(interrupt),
        samples as u32,
        (samples >> 32) as u32 | INCREMENT | READ_128,
        fifo as u32,
        (fifo >> 32) as u32,
        bytes as u32,
        (block >> 5) as u32,
        0,
    ])
}

pub fn dma_frame(source: u32, info: u32, base: u64, channels: u8) -> Option<u32> {
    let position = (u64::from(info & 0xff) << 32) | u64::from(source);
    let stride = u64::from(channels) * 4;
    let offset = position.checked_sub(base)?;
    if stride == 0 || offset > u64::from(RING_FRAMES) * stride {
        return None;
    }
    // An end-of-descriptor read before reload still belongs to the old loop.
    Some(((offset / stride) as u32).min(RING_FRAMES - 1))
}
