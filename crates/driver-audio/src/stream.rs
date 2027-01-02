// SPDX-License-Identifier: MIT
//! Stream setup from drivers/audio/{hdmi_audio_bcm2712.cpp,hdmi_audio_format.hpp}.
//! The clock readback and InfoFrame follow drivers/display/{hdmi_clock_bcm2712,
//! raster_clock,hdmi_packets}.hpp and drivers/audio/audio_image.hpp.
#![forbid(unsafe_code)]

use crate::format::{self, StreamFormat, StreamWords};
use crate::hdmi::clock;
use crate::sink::LpcmRates;
use crate::transport;

// Each BCM2708 MAI threshold occupies six bits. D0 shifts the upper
// three fields down one bit. Both low and high watermarks are equal.
const DREQ_THRESHOLD: u32 = 28;
const PANIC_THRESHOLD: u32 = 16;
const _: () = assert!(DREQ_THRESHOLD <= 0x3f && PANIC_THRESHOLD <= 0x3f);

/// A single generation-checked snapshot in the hardware read order.
#[derive(Default)]
#[repr(C)]
pub struct Mode {
    pub rm: u32,
    pub reference: u32,
    pub post: u32,
    pub vco: u32,
    pub horizontal_a: u32,
    pub horizontal_b: u32,
    pub depth: u32,
}

impl Mode {
    fn tmds(&self) -> u32 {
        let divider = self.vco & clock::DIVIDER_MASK;
        if self.reference & 0x23ff != clock::PHY_REFERENCE
            || self.post & 31 != clock::PHY_POST
            || self.vco & clock::DIVIDER_TAG == 0
            || divider == 0
            || self.rm & clock::COUNT_TAG == 0
        {
            return 0;
        }
        // The unsigned Q9.22 multiplier and ten-bit divider bound both
        // products to u64. Allow 50 Hz at the edges only for audio readback.
        let numerator = clock::REFERENCE_HZ * u64::from(self.rm & clock::COUNT_MASK);
        if !((clock::LOWER_HZ - 50) * clock::SCALE..=(clock::UPPER_HZ + 50) * clock::SCALE)
            .contains(&numerator)
        {
            return 0;
        }
        let denominator = clock::SCALE * clock::STRIDE * u64::from(divider);
        let hz = (numerator + denominator / 2) / denominator;
        if (clock::MIN_PIXEL_HZ as u64..=clock::MAX_PIXEL_HZ as u64).contains(&hz) {
            hz as u32
        } else {
            0
        }
    }

    fn packets(&self, tmds: u32) -> u32 {
        format::packets_per_second(tmds, self.horizontal_a, self.horizontal_b, self.depth)
    }

    pub fn filter_rates(&self, sink: &mut LpcmRates) {
        format::filter_rates(sink, self.packets(self.tmds()))
    }

    pub fn plan(
        &self,
        sink: LpcmRates,
        stream: StreamFormat,
        revision: u32,
    ) -> Result<Plan, Status> {
        let tmds = self.tmds();
        let channels = u32::from(stream.channels);
        let rate = format::supported_format(sink, stream).ok_or(Status::Unavailable)?;
        if !format::fits_link(channels, stream.hz, self.packets(tmds)) {
            return Err(Status::Unavailable);
        }
        let words = format::stream_words(tmds, rate.hz, rate.n, channels).ok_or(Status::Clock)?;
        Ok(Plan {
            words,
            tmds,
            divider: rate.mai_divider,
            pcm: (2 << 16) | (u32::from(rate.mai_code) << 8),
            thresholds: if revision == 0x54 {
                (PANIC_THRESHOLD << 23)
                    | (PANIC_THRESHOLD << 15)
                    | (DREQ_THRESHOLD << 7)
                    | DREQ_THRESHOLD
            } else {
                (PANIC_THRESHOLD << 24)
                    | (PANIC_THRESHOLD << 16)
                    | (DREQ_THRESHOLD << 8)
                    | DREQ_THRESHOLD
            },
            info: info_frame(stream.channels),
            iec_rate: rate.iec_code,
            word_length: transport::word_length(u32::from(stream.bits)),
        })
    }
}

// Only the verified 2, 6 and 8 channel layouts reach this encoder. The frame
// names the speaker layout and channel count. All other payload bytes are zero.
const fn info_frame(channels: u8) -> [u32; 9] {
    let speakers = match channels {
        8 => 0x13,
        6 => 0x0b,
        _ => 0,
    };
    let count = channels - 1;
    let checksum = 0u8.wrapping_sub(0x84 + 1 + 10 + count + speakers);
    let mut words = [0; 9];
    words[0] = 0x000a_0184;
    words[1] = checksum as u32 | ((count as u32) << 8);
    words[2] = speakers as u32;
    words
}

const _: () = {
    assert!(info_frame(2)[0] != 0 && info_frame(6)[0] != 0 && info_frame(8)[0] != 0);
};

pub enum Status {
    Unavailable,
    Clock,
}

#[repr(C)]
pub struct Plan {
    pub words: StreamWords,
    pub tmds: u32,
    pub divider: u32,
    pub pcm: u32,
    pub thresholds: u32,
    pub info: [u32; 9],
    pub iec_rate: u8,
    pub word_length: u8,
}

#[repr(C)]
pub struct Route {
    pub dreq: u32,
    pub config: u32,
}

// Preserve the firmware's DMA4 channel policy from dma4_channel.hpp.
const fn persistent_policy(request: u32) -> u32 {
    const QOS: u32 = 0xff << 16;
    const WAIT_FOR_WRITES: u32 = 1 << 28;
    const DISDEBUG: u32 = 1 << 29;
    request & (QOS | WAIT_FOR_WRITES | DISDEBUG)
}

const _: () = assert!(persistent_policy(u32::MAX) == 0x30ff_0000);

pub const fn dma_route(port: u32, revision: u32, request: u32) -> Route {
    // Only translate C0 device-tree requests on D0 silicon.
    let dreq = match (revision, port, request & 31) {
        (0x54, 0, 10) => 12,
        (0x54, 1, 17) => 13,
        (_, _, dreq) => dreq,
    };
    Route {
        dreq,
        config: (3 << 8) | persistent_policy(request),
    }
}

// The slot fixture covers C0, D0 without the overlay and D0 with its
// requests already remapped by bcm2712d0.dtbo.
const _: () = {
    assert!(dma_route(0, 0x53, 10).dreq == 10);
    assert!(dma_route(1, 0x53, 17).dreq == 17);
    assert!(dma_route(0, 0x54, 10).dreq == 12);
    assert!(dma_route(1, 0x54, 17).dreq == 13);
    assert!(dma_route(0, 0x54, 12).dreq == 12);
    assert!(dma_route(1, 0x54, 13).dreq == 13);
};
