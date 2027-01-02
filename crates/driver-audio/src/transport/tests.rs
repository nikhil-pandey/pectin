// SPDX-License-Identifier: MIT
//! PCM and surround data from tests/drivers/{hdmi_audio_slot_test.cpp,stereo_reader.hpp} at 0022adac.

use super::{Dma, RING_FRAMES, Ring};
use crate::format::StreamFormat;
use crate::sink::LpcmRates;
use crate::stream::{Mode, dma_route};

const FRAMES: usize = 64 * 192;
const _: () = assert!(RING_FRAMES as usize == FRAMES);

fn describe(ring: &Ring, buffer: &mut [u32], port: u32, chip: u32, format: StreamFormat) {
    // The mock presents 1080p60 and all LPCM rates on both outputs.
    let mode = Mode {
        rm: 0x9810_0000,
        reference: 0x2036,
        post: 9,
        vco: 0x407,
        horizontal_a: 88 << 16 | 1920,
        horizontal_b: 148 << 16 | 44,
        depth: 0,
    };
    let sink = LpcmRates {
        rates: [[0x7f; 3]; 3],
    };
    let Ok(plan) = mode.plan(sink, format, chip) else {
        panic!("expected the slot fixture's format to be supported");
    };
    ring.configure(plan.iec_rate, plan.word_length, format.channels);
    let request = if port == 0 { 10 } else { 17 };
    let dma = Dma {
        physical: 0x20_0000,
        fifo: if port == 0 {
            0x0010_7c72_001c
        } else {
            0x0010_7c72_003c
        },
        request: dma_route(port, chip, request).dreq,
        interrupt: false,
    };
    let (samples, descriptor) = buffer.split_at_mut(8 * FRAMES);
    assert!(ring.describe(
        dma,
        |words| descriptor.copy_from_slice(&words),
        |index, word| samples[index] = word,
    ));
    assert_eq!(descriptor[5], RING_FRAMES * u32::from(format.channels) * 4);
}

// Independent stereo_reader checks. Decode the low 16 signed bits of each
// left-aligned sample and include both status and parity in the bit count.
fn check_pair(buffer: &[u32], frame: usize, status: &[u8; 24], left: i16, right: i16) {
    let index = frame % 192;
    let expected = (status[index / 8] >> (index % 8)) & 1;
    for (channel, sample) in [left, right].into_iter().enumerate() {
        let word = buffer[2 * frame + channel];
        let tag = if channel == 1 {
            4
        } else if index == 0 {
            8
        } else {
            2
        };
        assert_eq!(word & 0x3000_0fff, tag);
        assert_eq!((word >> 4).count_ones() & 1, 0);
        assert_eq!((word >> 12) as i16, sample);
        assert_eq!((word >> 30) & 1, u32::from(expected));
    }
}

#[test]
fn check_pcm_ring() {
    let rates = [
        (32_000, 3),
        (44_100, 0),
        (48_000, 2),
        (88_200, 8),
        (96_000, 10),
        (176_400, 12),
        (192_000, 14),
    ];
    let mut buffer = std::vec![0; 8 * FRAMES + 8];
    let ring = Ring::new();
    for port in [0, 1] {
        for chip in [0x53, 0x54] {
            for (hz, code) in rates {
                let format = StreamFormat {
                    hz,
                    channels: 2,
                    bits: 16,
                };
                describe(&ring, &mut buffer, port, chip, format);
                let saved = buffer[8 * FRAMES..].to_vec();
                let mut status = [0u8; 24];
                status[..5].copy_from_slice(&[4, 0, 0, code, 2]);
                for frame in 0..FRAMES {
                    check_pair(&buffer, frame, &status, 0, 0);
                }
                for i in 0..=u16::MAX {
                    let frame = (usize::from(i) + FRAMES - 1) % FRAMES;
                    let left = i as i16;
                    let right = (i ^ 0xaaaa) as i16;
                    let samples = [i32::from(left) * 256, i32::from(right) * 256];
                    ring.write_frame(
                        frame as u32,
                        |channel| samples[channel],
                        |index, word| buffer[index] = word,
                    );
                    check_pair(&buffer, frame, &status, left, right);
                }
                assert_eq!(&buffer[8 * FRAMES..], saved);
            }
        }
    }
}

#[test]
fn check_surround() {
    let mut buffer = std::vec![0; 8 * FRAMES + 8];
    let ring = Ring::new();
    for port in [0, 1] {
        for channels in [2, 6, 8] {
            for (bits, length) in [(16, 2), (20, 0x0a), (24, 0x0b)] {
                for (hz, rate) in [(48_000, 2), (192_000, 14)] {
                    describe(
                        &ring,
                        &mut buffer,
                        port,
                        0x54,
                        StreamFormat { hz, channels, bits },
                    );
                    let mut status = [0u8; 24];
                    status[..5].copy_from_slice(&[4, 0, 0, rate, length]);
                    let count = usize::from(channels);
                    let check = |buffer: &[u32], frame: usize, channel: usize, sample: i32| {
                        let slot = [0, 1, 3, 2, 4, 5, 6, 7][channel];
                        let word = buffer[frame * count + slot];
                        let index = frame % 192;
                        let tag = if slot != 0 {
                            4
                        } else if index == 0 {
                            8
                        } else {
                            2
                        };
                        assert_eq!(word & 15, tag);
                        assert_eq!(word >> 4 & 0xff_ffff, sample as u32 & 0xff_ffff);
                        assert_eq!(word >> 28 & 3, 0);
                        assert_eq!(
                            word >> 30 & 1,
                            u32::from(status[index / 8] >> (index % 8) & 1)
                        );
                        assert_eq!((word >> 4).count_ones() & 1, 0);
                    };
                    for frame in 0..FRAMES {
                        for channel in 0..count {
                            check(&buffer, frame, channel, 0);
                        }
                    }
                    for frame in 0..FRAMES {
                        let mut samples = [0; 8];
                        for (channel, sample) in samples[..count].iter_mut().enumerate() {
                            let value = ((frame * 8 + channel) as u32).wrapping_mul(2_654_435_761);
                            *sample = ((value as i32) >> (32 - bits)) * (1 << (24 - bits));
                        }
                        ring.write_frame(
                            frame as u32,
                            |channel| samples[channel],
                            |index, word| buffer[index] = word,
                        );
                        for (channel, &sample) in samples[..count].iter().enumerate() {
                            check(&buffer, frame, channel, sample);
                        }
                    }
                }
            }
        }
    }
}
