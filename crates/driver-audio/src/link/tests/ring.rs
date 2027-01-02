// SPDX-License-Identifier: MIT
//! PCM and surround data from tests/drivers/{hdmi_audio_slot_test.cpp,stereo_reader.hpp} at 0022adac.
//! Link startup, register and capability cases from hdmi_audio_slot_test.cpp at e0412a09.

use super::{AUDIO, Bank, Case, HPD, Link, LpcmRates, PHYSICAL, Registers, StreamFormat};
use crate::ffi::callback::Callback;
use crate::ffi::mapped;
use crate::link::{dma, notifications};
use crate::transport::RING_FRAMES;
use core::cell::Cell;
use core::sync::atomic::AtomicU32;

const FRAMES: usize = 64 * 192;
const _: () = assert!(RING_FRAMES as usize == FRAMES);

impl Case {
    fn play(&mut self, hz: u32, channels: u8, bits: u8) -> bool {
        self.format = StreamFormat { hz, channels, bits };
        self.start()
    }

    fn offered(&self) -> Option<[[u8; 3]; 3]> {
        Link {
            io: &self.io,
            state: self.io.generation(),
        }
        .offered_rates(|| LpcmRates { rates: self.rates })
        .map(|sink| sink.rates)
    }

    fn check_position(&mut self, channels: u8) {
        for frame in [0, 1, RING_FRAMES - 1, RING_FRAMES] {
            let at = PHYSICAL + u64::from(frame) * u64::from(channels) * 4;
            *self.word(Bank::Dma, 0x14) = at as u32;
            *self.word(Bank::Dma, 0x18) = (at >> 32) as u32;
            let expected = if frame == RING_FRAMES {
                frame - 1
            } else {
                frame
            };
            assert_eq!(dma::frame(&self.io, &self.ring, PHYSICAL), Some(expected));
        }
    }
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
    for port in [0, 1] {
        for chip in [0x53, 0x54] {
            let mut case = Case::new(port, chip, false, 32_000);
            case.reset();
            for (hz, code) in rates {
                case.clear();
                assert!(case.play(hz, 2, 16) && case.trial().starts == 1);
                let buffer = &mut case.buffer;
                assert_eq!(buffer[8 * FRAMES + 5], RING_FRAMES * 2 * 4);
                let saved = buffer[8 * FRAMES..].to_vec();
                let mut status = [0u8; 24];
                status[..5].copy_from_slice(&[4, 0, 0, code, 2]);
                for frame in 0..FRAMES {
                    check_pair(buffer, frame, &status, 0, 0);
                }
                // Start each writer with silence so a previous store cannot
                // hide a missing write in the other path.
                let mut sweep = buffer.clone();
                let generate = |i: u16| {
                    let frame = (usize::from(i) + FRAMES - 1) % FRAMES;
                    let left = i as i16;
                    let right = (i ^ 0xaaaa) as i16;
                    let samples = [i32::from(left) * 256, i32::from(right) * 256];
                    (frame, left, right, samples)
                };
                for i in [0u16, 1, u16::MAX] {
                    let (frame, left, right, samples) = generate(i);
                    mapped::publish(&mut case.ring, buffer, case.format, frame, &samples);
                    check_pair(buffer, frame, &status, left, right);
                }
                assert_eq!(&buffer[8 * FRAMES..], saved);
                for i in 0..=u16::MAX {
                    let (frame, left, right, samples) = generate(i);
                    case.ring
                        .write_frame(frame as u32, samples.iter().copied(), |index, word| {
                            sweep[index] = word
                        });
                    check_pair(&sweep, frame, &status, left, right);
                }
                assert_eq!(&sweep[8 * FRAMES..], saved);
                assert!(case.stop() && !case.session.owned && !case.session.dma_stuck);
                assert_eq!(case.trial().resets, 1);
                assert_eq!(&case.buffer[8 * FRAMES..], saved);
            }
        }
    }
}

#[test]
fn check_surround() {
    let layouts = [
        (2, 0x3028, 0x03, 0x10, [0x000a_0184, 0x0170, 0]),
        (6, 0x3068, 0x3f, 0x0054_3210, [0x000a_0184, 0x0561, 0x0b]),
        (8, 0x3088, 0xff, 0x7654_3210, [0x000a_0184, 0x0757, 0x13]),
    ];
    for port in [0, 1] {
        for (channels, control, mask, map, info) in layouts {
            for (bits, length) in [(16, 2), (20, 0x0a), (24, 0x0b)] {
                let mut case = Case::new(port, 0x54, true, 48_000);
                case.reset();
                for (hz, rate) in [(48_000, 2), (192_000, 14)] {
                    case.clear();
                    assert!(case.play(hz, channels, bits));
                    let rate_code = if hz == 48_000 { 9 } else { 15 };
                    assert_eq!(*case.word(Bank::Mai, 0), control);
                    assert_eq!(*case.word(Bank::Mai, 8), (2 << 16) | (rate_code << 8));
                    assert_eq!(*case.word(Bank::Hdmi, 0xa8), 0x0c00_0000 | mask);
                    assert_eq!(*case.word(Bank::Hdmi, 0xc0), 0x2100_2000 | mask);
                    assert_eq!(*case.word(Bank::Hdmi, 0xa4), map);
                    for i in 0..9 {
                        let word = info.get(i).copied().unwrap_or(0);
                        assert_eq!(*case.word(Bank::Packet, AUDIO + 4 * i as u32), word);
                    }
                    let buffer = &mut case.buffer;
                    assert_eq!(
                        buffer[8 * FRAMES + 5],
                        RING_FRAMES * u32::from(channels) * 4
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
                            check(buffer, frame, channel, 0);
                        }
                    }
                    let generate = |frame: usize| {
                        let mut samples = [0; 8];
                        for (channel, sample) in samples[..count].iter_mut().enumerate() {
                            let value = ((frame * 8 + channel) as u32).wrapping_mul(2_654_435_761);
                            *sample = ((value as i32) >> (32 - bits)) * (1 << (24 - bits));
                        }
                        samples
                    };
                    let mut sweep = buffer.clone();
                    for frame in [0, 1, FRAMES - 1] {
                        let samples = generate(frame);
                        mapped::publish(&mut case.ring, buffer, case.format, frame, &samples);
                        for (channel, &sample) in samples[..count].iter().enumerate() {
                            check(buffer, frame, channel, sample);
                        }
                    }
                    for frame in 0..FRAMES {
                        let samples = generate(frame);
                        case.ring.write_frame(
                            frame as u32,
                            samples.iter().copied(),
                            |index, word| sweep[index] = word,
                        );
                        for (channel, &sample) in samples[..count].iter().enumerate() {
                            check(&sweep, frame, channel, sample);
                        }
                    }
                    case.check_position(channels);
                    assert!(case.stop());
                }
            }
        }
    }

    check_sink_capabilities();
}

fn check_sink_capabilities() {
    // Short blanking reduces the available packet rate.
    let mut case = Case::new(0, 0x54, true, 48_000);
    case.reset();
    assert_eq!(case.offered(), Some([[0x7f; 3]; 3]));
    *case.word(Bank::Hdmi, 0xec) = (8 << 16) | 2560;
    *case.word(Bank::Hdmi, 0xf0) = (40 << 16) | 32;
    case.clear();
    assert_eq!(case.offered(), Some([[0x7f; 3], [0; 3], [0; 3]]));
    assert!(!case.play(48_000, 8, 24) && case.trial().other_writes == 0 && !case.session.owned);
    assert!(case.play(192_000, 2, 24) && case.stop());
    *case.word(Bank::Hdmi, HPD) = 0;
    assert!(case.offered().is_none());

    // check_sink from hdmi_audio_slot_test.cpp at 6eb0a91a reuses the
    // saved 128 bytes. Only reconnecting after invalidation calls the handler.
    case.reset();
    static REFRESH: fn(&Cell<u32>) = |changes| changes.set(changes.get() + 1);
    let changes = Cell::new(0);
    let callback = Callback::new();
    callback.register(Some(&REFRESH), core::ptr::null_mut());
    let state = AtomicU32::new(case.io.generation());
    let edid = [0; 128];
    let reconnect = || {
        notifications::reconnect(
            &case.io,
            &state,
            0,
            || Some(&edid),
            |bytes| bytes == edid,
            |_, _| unreachable!(),
            || callback.deliver(|handler, _| handler(&changes)),
        );
    };
    reconnect();
    assert_eq!(changes.get(), 0);
    notifications::invalidate(&case.io, &state);
    assert_eq!(changes.get(), 0);
    reconnect();
    assert_eq!(changes.get(), 1);
    callback.register(None, core::ptr::null_mut());

    // Reject unlisted rates, depths and layouts before any interface writes.
    case.reset();
    case.rates = [[4, 0, 4], [4, 0, 0], [0; 3]];
    for (hz, channels, bits) in [
        (48_000, 2, 20),
        (48_000, 8, 16),
        (48_000, 6, 24),
        (0, 2, 16),
        (48_000, 4, 16),
        (96_000, 6, 16),
    ] {
        assert!(!case.play(hz, channels, bits));
    }
    assert_eq!(case.trial().other_writes, 0);
    assert!(case.play(48_000, 6, 16) && case.stop());
}
