// SPDX-License-Identifier: MIT
//! EDID extension, HDR and overscan fixtures from tests/drivers at 064a5345.
#![forbid(unsafe_code)]

use crate::edid::{Descriptor, ExtensionTiming, block_count, display_id};
use crate::modes::Entry;
use crate::modes::edid::EdidMode;
use std::vec::Vec;

#[test]
fn block_counts() {
    let mut base = [0; 128];
    let mut extension = [0; 7];
    assert_eq!(block_count(base[126], None), 1);
    base[126] = 1;
    assert_eq!(block_count(base[126], Some(&extension)), 2);
    assert_eq!(block_count(base[126], None), 2);

    // HDMI Forum override. Old readers see one extension, newer readers see two.
    extension = [0x02, 0x03, 0x4f, 0xf1, 0xe2, 0x78, 0x02];
    assert_eq!(block_count(base[126], Some(&extension)), 3);
    assert_eq!(block_count(base[126], None), 2);
    extension[6] = 200;
    assert_eq!(block_count(base[126], Some(&extension)), 4);
    extension[6] = 0;
    assert_eq!(block_count(base[126], Some(&extension)), 2);
    extension[6] = 2;
    base[126] = 0;
    assert_eq!(block_count(base[126], Some(&extension)), 1);
    base[126] = 1;
    for at in [0, 2, 4, 5] {
        let mut other = extension;
        other[at] = 0;
        assert_eq!(block_count(base[126], Some(&other)), 2);
    }
    base[126] = 255;
    assert_eq!(block_count(base[126], None), 4);
}

// Supply exactly one block. The mailbox checks the first CTA extension's checksum.
fn extension(mut block: [u8; 128], first: bool) -> EdidMode {
    block[127] = block[..127]
        .iter()
        .fold(0u8, |sum, &byte| sum.wrapping_sub(byte));
    let mut mode = EdidMode::default();
    mode.extension(&block, first);
    mode
}

const SIZE: [u8; 12] = [0x4a, 0x24, 0x50, 0x0f, 0, 0x14, 0x70, 8, 0, 0, 0, 0];

fn section(version: u8, sections: &[(u8, &[u8])]) -> [u8; 128] {
    let mut block = [0; 128];
    block[..2].copy_from_slice(&[0x70, version]);
    let mut at = 5;
    for &(tag, bytes) in sections {
        block[at] = tag;
        block[at + 2] = bytes.len() as u8;
        at += 3;
        block[at..at + bytes.len()].copy_from_slice(bytes);
        at += bytes.len();
    }
    block[2] = (at - 5) as u8;
    block
}

fn read(block: &[u8; 128]) -> ((u16, u16), Vec<ExtensionTiming>) {
    let mut native = (0, 0);
    let mut timings = Vec::new();
    display_id(block, |entry| match entry {
        Descriptor::Native(size) => native = (size.width, size.height),
        Descriptor::Timing(timing) => timings.push(timing),
    });
    (native, timings)
}

// The mailbox uses the preferred bit to infer a missing panel size, then drops it.
#[test]
fn display_id_descriptors() {
    // 3440x1440 at 59.97 Hz with 160 and 41 blanking.
    let timing = |clock: u32, options| {
        let [a, b, c, _] = (clock - 1).to_le_bytes();
        [
            a, b, c, options, 0x6f, 0x0d, 0x9f, 0, 0x2f, 0x80, 0x1f, 0, 0x9f, 5, 0x28, 0, 2, 0, 9,
            0,
        ]
    };
    for (version, clock, size_tag, tag, other) in
        [(0x13, 31975, 1, 3, 0x22), (0x20, 319750, 0x21, 0x22, 3)]
    {
        let descriptor = timing(clock, 0x80);
        let (native, timings) = read(&section(
            version,
            &[
                (size_tag, &SIZE),
                (0x7f, &[1, 2, 3]),
                (tag, &descriptor),
                (other, &descriptor),
            ],
        ));
        assert_eq!(native, (5120, 2160));
        assert_eq!(timings.len(), 1);
        let t = &timings[0];
        assert!(t.clock_khz == 319750 && t.preferred && t.h_positive && !t.v_positive);
        assert_eq!(
            (t.width, t.h_blank, t.h_front, t.h_sync),
            (3440, 160, 48, 32)
        );
        assert_eq!(
            (t.height, t.v_blank, t.v_front, t.v_sync),
            (1440, 41, 3, 10)
        );
    }

    let mut two = timing(31975, 0).to_vec();
    two.extend(timing(31975, 0x10));
    two.push(9);
    let (native, timings) = read(&section(0x13, &[(3, &two)]));
    assert_eq!(timings.len(), 1);
    assert!(!timings[0].preferred && native.0 == 0);
}

#[test]
fn damaged_sections() {
    let width = |block| {
        let ((width, _), _) = read(&block);
        assert_eq!(extension(block, false).native_w, width);
        width
    };
    let mut other = section(0x13, &[(1, &SIZE)]);
    other[0] = 2;
    assert_eq!(width(other), 0);
    let mut shorter = section(0x13, &[(1, &SIZE)]);
    shorter[2] -= 1;
    assert_eq!(width(shorter), 0);
    assert_eq!(width(section(0x13, &[(0, &[]), (1, &SIZE)])), 0);

    // Every length, including those extending past the 128-byte block.
    for length in 0..=255 {
        for tag in [0x01, 0x03, 0x21, 0x22] {
            for version in [0x13, 0x20] {
                let mut block = [0xff; 128];
                block[0] = 0x70;
                block[1] = version;
                block[2] = length;
                block[5] = tag;
                block[7] = length;
                std::hint::black_box(read(&block));
                std::hint::black_box(extension(block, false));
            }
        }
    }
}

#[test]
fn hdr_metadata() {
    // A 1440p monitor with 30 and 36 bit HDMI, HDR metadata and BT.2020.
    let mut cta = [0; 128];
    cta[..23].copy_from_slice(&[
        2, 3, 23, 0x70, 0x67, 0x03, 0x0c, 0x00, 0x10, 0x00, 0x38, 0x44, 0xe3, 0x05, 0xc0, 0x00,
        0xe6, 0x06, 0x05, 0x01, 0x62, 0x62, 0x00,
    ]);
    let sink = extension(cta, true).hdr;
    assert!(sink.ready());
    assert_eq!((sink.peak, sink.average, sink.darkest), (0x62, 0x62, 0));
    for end in 0..23 {
        cta[2] = end;
        assert!(!extension(cta, true).hdr.ready());
    }
    cta[2] = 23;
    // Ten bits, BT.2020, PQ and the metadata are all needed.
    for at in [10, 14, 18, 19] {
        let mut less = cta;
        less[at] = 0;
        assert!(!extension(less, true).hdr.ready());
    }
}

#[test]
fn underscan() {
    const OVERSCAN: u8 = 1;
    const UNDERSCAN: u8 = 2;
    const SELECTABLE: u8 = 3;
    let check = |cta, preferred, vic, expected| {
        let mode = extension(cta, true);
        assert_eq!(mode.scan.timing(preferred, vic), expected);
        let entry = Entry {
            flags: u8::from(preferred),
            vic,
            ..Entry::default()
        };
        let mut words = [0; 20];
        entry.ioav_timing(Some(&mode.scan), &mut words);
        assert_eq!(words[19], u32::from(expected));
    };
    let mut cta = [0; 128];
    cta[..4].copy_from_slice(&[2, 3, 4, 0]);
    check(cta, true, 16, OVERSCAN);
    check(cta, false, 0, OVERSCAN);
    cta[3] = 0x80;
    check(cta, false, 16, OVERSCAN);
    check(cta, false, 0, UNDERSCAN);
    check(cta, false, 1, UNDERSCAN);
    // A video block followed by capabilities for computer and television formats.
    cta[4..9].copy_from_slice(&[0x41, 16, 0xe2, 0, 0x0e]);
    cta[2] = 9;
    cta[3] = 0;
    check(cta, true, 16, UNDERSCAN);
    check(cta, true, 0, SELECTABLE);
    cta[8] |= 0x10;
    check(cta, true, 16, OVERSCAN);
    check(cta, false, 16, UNDERSCAN);
    cta[2] = 8;
    check(cta, false, 16, OVERSCAN);
    cta[2] = 255;
    check(cta, false, 16, OVERSCAN);
}
