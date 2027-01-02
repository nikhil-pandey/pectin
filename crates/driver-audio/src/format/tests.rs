// SPDX-License-Identifier: MIT
//! Port of tests/drivers/hdmi_formats_test.cpp.

use super::*;
use crate::sink::{has_speakers, lpcm_rates};

const STEREO: [[u8; 3]; 3] = [[0x7f; 3], [0; 3], [0; 3]];
const SURROUND: &[u8] = &[0x23, 0x0f, 0x7f, 0x07];

// A base block followed by a CTA-861 extension with the given data blocks.
fn parse(blocks: &[&[u8]], basic_audio: bool) -> [[u8; 3]; 3] {
    let mut edid = [0; 256];
    edid[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
    edid[126] = 1;
    let extension = &mut edid[128..];
    extension[0] = 2;
    extension[1] = 3;
    extension[3] = if basic_audio { 0x40 } else { 0 };
    let mut end = 4;
    for block in blocks {
        extension[end..end + block.len()].copy_from_slice(block);
        end += block.len();
    }
    extension[2] = end as u8;
    for block in edid.as_chunks_mut::<128>().0 {
        block[127] = block[..127].iter().copied().fold(0, u8::wrapping_sub);
    }
    lpcm_rates(&edid).rates
}

#[test]
fn edid_rates_and_speakers() {
    let basic = [[7, 0, 0], [0; 3], [0; 3]];
    assert_eq!(parse(&[], false), [[0; 3]; 3]);
    assert_eq!(parse(&[], true), basic);
    // Widths keep their own rates across descriptors. Another codec adds no PCM.
    assert_eq!(
        parse(&[&[0x26, 9, 7, 7, 9, 0x18, 1]], true),
        [[0x1f, 7, 7], [0; 3], [0; 3]]
    );
    assert_eq!(parse(&[&[0x23, 0x15, 0x7f, 7]], true), basic);
    assert_eq!(parse(&[SURROUND], true), STEREO);
    assert_eq!(parse(&[SURROUND, &[0x83, 1, 0, 0]], true), STEREO);
    let six = [[0x7f; 3], [0x7f; 3], [0; 3]];
    let eight = [[0x7f; 3]; 3];
    assert_eq!(parse(&[SURROUND, &[0x83, 0x0f, 0, 0]], true), six);
    assert_eq!(parse(&[SURROUND, &[0x83, 0x4f, 0, 0]], true), eight);
    assert_eq!(parse(&[SURROUND, &[0x83, 0x0f, 8, 0]], true), eight);
    assert_eq!(parse(&[&[0x83, 0x4f, 0, 0], SURROUND], true), eight);
    assert_eq!(
        parse(&[&[0x23, 0x0d, 4, 1], &[0x83, 0x4f, 0, 0]], true),
        [[7, 0, 0], [4, 0, 0], [0; 3]]
    );
    assert!(!has_speakers(0x4b, 6) && has_speakers(0, 2));
    assert_eq!(parse(&[SURROUND, &[0x83, 0x4b, 0, 0]], true), STEREO);
}

#[test]
fn room_for_surround() {
    let timing = |low: u32, high: u32| high << 16 | low;
    let full_hd = packets_per_second(148_500_000, timing(1920, 88), timing(44, 148), 0);
    assert_eq!(full_hd, 405_000);
    assert!(fits_link(8, 192_000, full_hd));
    assert_eq!(
        packets_per_second(185_625_000, timing(1920, 88), timing(44, 148), 5),
        540_000
    );
    let sd = packets_per_second(27_000_000, timing(720, 16), timing(62, 60), 4);
    assert_eq!(sd, 62_936);
    assert!(fits_link(8, 48_000, sd));
    assert!(!fits_link(6, 88_200, sd));
    assert!(fits_link(2, 192_000, sd));
    assert_eq!(
        packets_per_second(148_500_000, timing(1920, 8), timing(32, 40), 0),
        0
    );
    assert_eq!(packets_per_second(148_500_000, 0, 0, 0), 0);
    let rates = [[0x7f, 0, 0x7f], [0x7f, 0, 0x7f], [4, 0, 0]];
    let mut sink = LpcmRates { rates };
    filter_rates(&mut sink, full_hd);
    assert_eq!(sink.rates, rates);
    filter_rates(&mut sink, sd);
    assert_eq!(sink.rates, [[0x7f, 0, 0x7f], [7, 0, 7], [4, 0, 0]]);
}

#[test]
fn stereo_by_default() {
    let stereo = |hz, bits| StreamFormat {
        hz,
        channels: 2,
        bits,
    };
    let preferred = |rates| default_format(LpcmRates { rates });
    assert!(preferred(STEREO) == stereo(48_000, 24));
    assert!(preferred([[7, 0, 0], [0; 3], [0; 3]]) == stereo(48_000, 16));
    assert!(preferred([[7, 0, 0x10], [4; 3], [0; 3]]) == stereo(48_000, 16));
    assert!(preferred([[2, 0, 0], [0; 3], [0; 3]]) == stereo(44_100, 16));
    assert!(supported_format(LpcmRates { rates: STEREO }, stereo(0, 16)).is_none());
    assert!(
        supported_format(
            LpcmRates { rates: STEREO },
            default_format(LpcmRates::default())
        )
        .is_none()
    );
}
