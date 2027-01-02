//! Expected register writes for the 256x128 synthetic NALs. The values below
//! come from their headers and the BCM2712 register layout in emit.c at 88080788.
//! No parsed fields or commands from the decoder under test enter this calculation.
#![forbid(unsafe_code)]

use super::contexts;
use std::vec::Vec;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Kind {
    Intra,
    Predicted,
    Bidirectional,
    Tiles,
    Wavefront,
}
use Kind::*;

fn write(reg: u32, value: u32) -> u64 {
    (u64::from(value) << 32) | u64::from(reg)
}

// H.265 Table 7-6 defaults in raster order. The parser stores diagonal scans.
const INTRA: [[u8; 8]; 8] = [
    [16, 16, 16, 16, 17, 18, 21, 24],
    [16, 16, 16, 16, 17, 19, 22, 25],
    [16, 16, 17, 18, 20, 22, 25, 29],
    [16, 16, 18, 21, 24, 27, 31, 36],
    [17, 17, 20, 24, 30, 35, 41, 47],
    [18, 19, 22, 27, 35, 44, 54, 65],
    [21, 22, 25, 31, 41, 54, 70, 88],
    [24, 25, 29, 36, 47, 65, 88, 115],
];
const INTER: [[u8; 8]; 8] = [
    [16, 16, 16, 16, 17, 18, 20, 24],
    [16, 16, 16, 17, 18, 20, 24, 25],
    [16, 16, 17, 18, 20, 24, 25, 28],
    [16, 17, 18, 20, 24, 25, 28, 33],
    [17, 18, 20, 24, 25, 28, 33, 41],
    [18, 20, 24, 25, 28, 33, 41, 54],
    [20, 24, 25, 28, 33, 41, 54, 71],
    [24, 25, 28, 33, 41, 54, 71, 91],
];

fn scaling(words: &mut Vec<u64>) {
    // Six flat 4x4 lists, then the repeated 8x8, 16x16 and 32x32 matrices.
    let mut coefficients = std::vec![16u8; 6 * 16];
    for repeat in [1, 2, 4] {
        for matrix in [INTRA, INTER] {
            for _ in 0..if repeat == 4 { 1 } else { 3 } {
                for row in matrix {
                    for _ in 0..repeat {
                        for value in row {
                            coefficients.extend(core::iter::repeat_n(value, repeat));
                        }
                    }
                }
            }
        }
    }
    assert_eq!(coefficients.len(), 4064);
    for (i, bytes) in coefficients.as_chunks::<4>().0.iter().enumerate() {
        words.push(write(0x2000 + 4 * i as u32, u32::from_le_bytes(*bytes)));
    }
}

fn region(words: &mut Vec<u64>, start: u32, end: u32, mode: u32, position: u32) {
    words.extend([
        write(0x10, start),
        write(0x14, end),
        write(0x0c, 0x2040_e000),
        write(0x30, 38),
        write(0x1c, mode),
        write(0x34, position),
    ]);
}

fn sync(words: &mut Vec<u64>, row: u32) {
    words.extend([
        write(0x38, row << 18 | 0x25),
        write(0x68, 0x14500),
        write(0x1c, if row == 3 { 0x70000 } else { 0x30000 }),
        write(0x34, row << 16 | 2),
    ]);
}

pub(super) fn segment(words: &mut Vec<u64>, kind: Kind, second: bool, payload: u32) {
    if second {
        if kind == Wavefront {
            sync(words, 0);
            words.push(write(0x38, 0xe1));
        } else {
            words.push(write(0x38, 0x40061));
        }
    }
    // The input starts one byte before a 64-byte boundary. After the NAL
    // header the payload starts 3, 8 or 9 bytes into the following unit.
    let offset = match kind {
        Predicted => 8,
        Bidirectional => 9,
        _ => 3,
    };
    words.extend([
        write(0x40, 0x401),
        write(0x44, payload),
        write(0x48, 0x80 + offset),
        write(0x48, 0x40 + offset),
    ]);
    match kind {
        Predicted => words.extend(contexts::commands(0, 25)),
        Bidirectional => words.extend(contexts::commands(1, 25)),
        Wavefront if second => words.push(write(0x68, 0x14014)),
        _ => words.extend(contexts::commands(2, 26)),
    }

    // Both inter headers swap CABAC models and weight their first reference.
    // The B picture also predicts from POC 2 using the default weights.
    let messages: &[u32] = match kind {
        Predicted => &[0x6c06, 0x60, 0, 25, 255, 17, 0, 25, 191, 0, 0],
        Bidirectional => &[
            0x2847, 0x60, 0, 25, 255, 17, 0, 25, 191, 0x61, 2, 17, 0, 17, 0, 17, 0, 0, 0,
        ],
        Tiles => &[0x4001, 0x400, 0],
        _ => &[0x4001, 0, 0],
    };
    words.push(write(
        0x60,
        messages.len() as u32 + if second { 256 } else { 0 },
    ));
    for (i, &value) in messages.iter().enumerate() {
        words.push(write(0x4000 + i as u32 * 4, value));
    }
    if matches!(kind, Tiles | Wavefront) {
        words.extend([write(0, 0x33aa_5253), write(4, 0x353311), write(8, 0x85)]);
        if !second {
            scaling(words);
        }
    } else {
        words.extend([write(0, 0x3388_5253), write(4, 0x253311), write(8, 0x85)]);
    }

    // Dependent segments keep the original slice origin.
    words.push(write(0x18, 0));
    if second {
        match kind {
            Tiles => region(words, 4, 0x10007, 0x2ffff, 4),
            Wavefront => region(words, 0, 0x10007, 0x20001, 0x10000),
            _ => unreachable!(),
        }
        return;
    }
    let (end, slice, qp, mode) = match kind {
        Intra => (0x30007, 0x2040_e000, 26, 0x6ffff),
        Predicted => (0x30007, 0x2040_d015, 25, 0x6ffff),
        Bidirectional => (0x30007, 0x2041_c115, 25, 0x6ffff),
        Tiles => (0x10003, 0x2040_e000, 38, 0xffff),
        Wavefront => (7, 0x2040_e000, 38, 0x20001),
    };
    words.extend([
        write(0x10, 0),
        write(0x14, end),
        write(0x64, end),
        write(0x0c, slice),
        write(0x30, qp),
        write(0x1c, mode),
        write(0x34, 0),
    ]);
}

pub(super) fn finish(words: &mut Vec<u64>, kind: Kind) {
    match kind {
        Tiles => {
            words.extend([write(0x38, 0x400e2), write(0x68, 0x14014)]);
            region(words, 0x20000, 0x30003, 0x4ffff, 0x20000);
            words.extend([write(0x38, 0xc0062), write(0x68, 0x14014)]);
            region(words, 0x20004, 0x30007, 0x6ffff, 0x20004);
        }
        Wavefront => {
            sync(words, 1);
            words.extend([write(0x38, 0x400e2), write(0x68, 0x14014)]);
            region(words, 0, 0x20007, 0x20001, 0x20000);
            sync(words, 2);
            words.extend([write(0x38, 0x800e2), write(0x68, 0x14014)]);
            region(words, 0, 0x30007, 0x60001, 0x30000);
            sync(words, 3);
        }
        _ => {}
    }
    words.push(write(0x38, 0xc00e1));
}
