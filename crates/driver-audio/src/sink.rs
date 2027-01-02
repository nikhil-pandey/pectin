// SPDX-License-Identifier: MIT
//! Playback compatibility profile from drivers/audio/hdmi_sink.hpp.
#![forbid(unsafe_code)]

pub const CHANNELS: [u8; 3] = [2, 6, 8];
pub const BITS: [u8; 3] = [16, 20, 24];

/// CTA rate flags for each channel count and sample width.
#[derive(Default)]
#[repr(C)]
pub struct LpcmRates {
    pub rates: [[u8; 3]; 3],
}

pub fn has_speakers(speakers: u16, channels: u32) -> bool {
    // The back and side pairs have used three different bits across CTA revisions.
    let pairs = ((speakers >> 3) & 1) + ((speakers >> 6) & 1) + ((speakers >> 11) & 1);
    channels <= 2 || (speakers & 7 == 7 && u32::from(pairs) >= channels.wrapping_sub(4) / 2)
}

fn valid_checksum(block: &[u8; 128]) -> bool {
    block.iter().copied().fold(0, u8::wrapping_add) == 0
}

fn audio_collection(mut data: &[u8], sink: &mut LpcmRates, speakers: &mut u16) {
    while let Some((&header, rest)) = data.split_first() {
        let Some((payload, tail)) = rest.split_at_checked(usize::from(header & 31)) else {
            return;
        };
        data = tail;
        match header >> 5 {
            4 => {
                if let Some(&low) = payload.first() {
                    *speakers |= u16::from(low);
                }
                if let Some(&high) = payload.get(1) {
                    *speakers |= u16::from(high) << 8;
                }
            }
            1 if payload.len().is_multiple_of(3) => {
                for &[format, rates, sizes] in payload.as_chunks::<3>().0 {
                    // Only LPCM with the reserved high bit clear. The count is
                    // a maximum, so smaller layouts inherit the same rates.
                    if format >> 3 != 1 {
                        continue;
                    }
                    for (row, channels) in sink.rates.iter_mut().zip(CHANNELS) {
                        if (format & 7) + 1 >= channels {
                            for (bit, mask) in row.iter_mut().enumerate() {
                                if sizes & (1 << bit) != 0 {
                                    *mask |= rates & 0x7f;
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

// Parse directly into the caller's local record. Returning a second
// nine-byte copy from the shared parser pulls in memcpy using XNU's x18.
#[inline]
pub fn lpcm_rates(bytes: &[u8]) -> LpcmRates {
    let mut sink = LpcmRates::default();
    collect_rates(bytes, &mut sink);
    sink
}

#[inline(never)]
fn collect_rates(bytes: &[u8], sink: &mut LpcmRates) {
    let Some((base, extensions)) = bytes.as_chunks::<128>().0.split_first() else {
        return;
    };
    if base[..8] != [0, 255, 255, 255, 255, 255, 255, 0] || !valid_checksum(base) {
        return;
    }

    let mut speakers = 0;
    for block in extensions.iter().take(usize::from(base[126])) {
        if !valid_checksum(block) || block[0] != 2 {
            continue;
        }
        let end = usize::from(block[2]);
        if end != 0 && !(4..=127).contains(&end) {
            continue; // Reject even the basic audio flag for an invalid offset.
        }
        if block[3] & 0x40 != 0 {
            sink.rates[0][0] |= 7;
        }
        if let Some(collection) = block.get(4..end) {
            audio_collection(collection, sink, &mut speakers);
        }
    }

    for (row, channels) in sink.rates.iter_mut().zip(CHANNELS) {
        if !has_speakers(speakers, u32::from(channels)) {
            *row = [0; 3];
        }
    }
}
