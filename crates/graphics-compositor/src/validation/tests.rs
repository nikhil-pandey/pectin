//! Target and texture declines from tests/graphics/validation_parity.c at 3764e180.
use super::{Surface, Validation};

pub(super) fn surface(fmt: i32) -> Surface {
    Surface {
        handle: 1,
        va: 16,
        width: 8,
        height: 4,
        pitch: 128,
        len: 1024,
        bpp: 4,
        fmt,
        alpha_offset: 512,
        alpha_pitch: 16,
        chroma_width: 4,
        chroma_height: 2,
        normalized: 1,
        linear: 1,
        next_width: 4,
        next_height: 2,
        next_pitch: 64,
        next_offset: 512,
        cpu: 1,
        alpha_cpu: 1,
        ..Surface::default()
    }
}

// Only the first decline is visible to clients. These combinations describe
// the accepted arguments in the fixture, before checking storage bounds.
fn target_reason(
    op: i32,
    dst: i32,
    blend: i32,
    edge: i32,
    taps: i32,
    formats: [i32; 2],
) -> Validation {
    if formats.contains(&16) {
        return Err(c"uint-tex");
    }
    match op {
        16 if !matches!((dst, blend), (5, 0 | 6)) => return Err(c"sdf-out-target"),
        19 if !matches!((blend, edge), (0 | 1, 0..=4)) => return Err(c"copy-clamp-args"),
        21 if !matches!((blend, edge), (0, 0..=2)) => return Err(c"cs-cap-ds-args"),
        22 if !matches!((blend, taps), (0 | 1, 0 | 1 | 8 | 102 | 164)) => {
            return Err(c"cs-blur-args");
        }
        23 if !matches!((dst, formats[0], blend, edge), (5, 6, 0, 0 | 1)) => {
            return Err(c"hdr-backdrop-args");
        }
        _ => {}
    }
    match (dst, op, blend) {
        (_, 16, 6) | (11, 19, 0) => Ok(()),
        (_, _, 6) => Err(c"sdfu-op"),
        (11, _, _) => Err(c"hdr10-op"),
        (0 | 1 | 4 | 5 | 8 | 9, _, _) => Ok(()),
        _ => Err(c"dst-bounds"),
    }
}

#[test]
fn target_arguments_and_stage_formats() {
    let taps = [-1, 0, 1, 8, 9, 101, 102, 164, 165];
    for op in 0..24 {
        for fmt in -1..=16 {
            let dst = surface(fmt);
            for blend in 0..=8 {
                for edge in -1..=5 {
                    for (j, taps) in taps.into_iter().enumerate() {
                        let formats = [if j % 2 == 1 { 6 } else { 0 }, if j == 2 { 16 } else { 2 }];
                        let expected = target_reason(op, fmt, blend, edge, taps, formats);
                        let copy_edge = if matches!(op, 19 | 21 | 23) { edge } else { 0 };
                        let blur_taps = if op == 22 { taps } else { 0 };
                        assert_eq!(
                            dst.target(op, blend, copy_edge, blur_taps, formats),
                            expected,
                            "op={op}, fmt={fmt}, blend={blend}, edge={edge}, taps={taps}"
                        );
                    }
                }
            }
        }
    }
}

// The base surface occupies 512 bytes. Its secondary plane and mip level
// start at 512. Change one field at a time and use the case name to predict
// which validation should fail for each backing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Base,
    NoAddress,
    OneByte,
    Misaligned,
    EndOffset,
    ZeroWidth,
    HugeWidth,
    ZeroHeight,
    Tall,
    TinyPitch,
    Pitch126,
    Short,
    FirstOnly,
    Offset514,
    Offset513,
    Pitch7,
    Pitch14,
    NoPixels,
    NoAlpha,
    NoChroma,
    TallChroma,
    Mip,
    NotNormalized,
    NotLinear,
    NoLevelWidth,
    HugeLevelHeight,
    TinyLevelPitch,
    OddLevelOffset,
}
use Change::*;

type Mutation = (Change, fn(&mut Surface));
const CASES: [Mutation; 28] = [
    (Base, |_| {}),
    (NoAddress, |s| s.va = 0),
    (OneByte, |s| s.bpp = 1),
    (Misaligned, |s| s.offset = 2),
    (EndOffset, |s| s.offset = u32::MAX - 3),
    (ZeroWidth, |s| s.width = 0),
    (HugeWidth, |s| s.width = u32::MAX),
    (ZeroHeight, |s| s.height = 0),
    (Tall, |s| s.height = 8193),
    (TinyPitch, |s| s.pitch = 3),
    (Pitch126, |s| s.pitch = 126),
    (Short, |s| s.len = 511),
    (FirstOnly, |s| s.len = 512),
    (Offset514, |s| s.alpha_offset = 514),
    (Offset513, |s| s.alpha_offset = 513),
    (Pitch7, |s| s.alpha_pitch = 7),
    (Pitch14, |s| s.alpha_pitch = 14),
    (NoPixels, |s| s.cpu = 0),
    (NoAlpha, |s| s.alpha_cpu = 0),
    (NoChroma, |s| s.chroma_width = 0),
    (TallChroma, |s| s.chroma_height = 5),
    (Mip, |s| s.mip = 1),
    (NotNormalized, |s| s.normalized = 0),
    (NotLinear, |s| s.linear = 0),
    (NoLevelWidth, |s| s.next_width = 0),
    (HugeLevelHeight, |s| s.next_height = u32::MAX),
    (TinyLevelPitch, |s| s.next_pitch = 1),
    (OddLevelOffset, |s| s.next_offset = 3),
];

fn destination_bounds(change: Change, fmt: i32, backing: i32) -> Validation {
    match (backing, fmt, change) {
        (0, _, _)
        | (
            _,
            _,
            NoAddress | OneByte | Misaligned | EndOffset | HugeWidth | Tall | TinyPitch | Short,
        )
        | (_, 8, FirstOnly | Pitch7) => Err(c"dst-bounds"),
        _ => Ok(()),
    }
}

fn texture_reason(change: Change, op: i32, slot: i32, fmt: i32, backing: i32) -> Validation {
    // Variable blur's first input is a summed-area table. Only QuartzCore
    // stage operations sample Y'CbCr. They precede the dimensional checks.
    match (op, slot, fmt) {
        (15, 0, 7) if !matches!(change, ZeroWidth | ZeroHeight) => {}
        (15, 0, _) => return Err(c"vblur-sat"),
        (_, _, -1 | 7 | 16) => return Err(c"tex-fmt"),
        (0 | 7 | 14..=23, _, 12..=15) => return Err(c"ycc-op"),
        _ => {}
    }
    if matches!(change, ZeroWidth | HugeWidth | ZeroHeight | TinyPitch)
        || (change == Pitch126 && fmt == 7)
    {
        return Err(c"tex-dims");
    }
    let cpu = backing == 0;
    let short = matches!(change, Short | Tall);
    if cpu && (short || matches!(change, NoPixels | Mip)) {
        return Err(c"tex-cpu-bounds");
    }
    if !cpu && (short || matches!(change, Misaligned | EndOffset | NoAddress)) {
        return Err(c"tex-bo-bounds");
    }
    // CPU pointers do not use BO offsets. X420 requires four-byte alignment,
    // while eight-bit CbCr needs only even pitches and BO offsets.
    match (fmt, cpu, change) {
        (8, true, NoAlpha | Pitch7) => return Err(c"xr10-2p-cpu"),
        (8, false, FirstOnly | Pitch7) => return Err(c"xr10-2p-bo-bounds"),
        (14 | 15, _, NoChroma | TallChroma | Pitch7)
        | (14 | 15, true, NoAlpha)
        | (14 | 15, false, FirstOnly | Offset513)
        | (15, false, Offset514)
        | (15, _, Pitch14 | Pitch126) => {
            return Err(if cpu {
                c"ycc-2p-cpu"
            } else {
                c"ycc-2p-bo-bounds"
            });
        }
        _ => {}
    }
    if backing == 1 {
        return Err(c"tex-alias-dst");
    }
    if (backing == 3 || change == Mip)
        && (matches!(fmt, 8 | 14 | 15)
            || matches!(
                change,
                FirstOnly
                    | NotNormalized
                    | NotLinear
                    | NoLevelWidth
                    | HugeLevelHeight
                    | TinyLevelPitch
                    | OddLevelOffset
            ))
    {
        return Err(c"tex-level-bounds");
    }
    Ok(())
}

#[test]
fn texture_and_destination_bounds() {
    for op in 0..24 {
        for slot in 0..2 {
            for fmt in -1..=16 {
                let mut formats = [0; 2];
                formats[slot as usize] = fmt;
                for backing in 0..4 {
                    for (change, mutate) in CASES {
                        let mut s = surface(fmt);
                        s.handle = [0, 1, 2, 2][backing as usize];
                        s.mip = u32::from(backing == 3);
                        mutate(&mut s);
                        // CPU descriptors have no BO address or offset.
                        if s.handle == 0 {
                            s.offset = 0;
                            s.va = 0;
                            s.alpha_offset = 0;
                        }
                        let texture = texture_reason(change, op, slot, fmt, backing);
                        let target = target_reason(op, fmt, 0, 0, 0, formats)
                            .and_then(|()| destination_bounds(change, fmt, backing));
                        assert_eq!(
                            s.texture(op, slot, 1),
                            texture,
                            "{change:?} op={op}, slot={slot}, fmt={fmt}, backing={backing}"
                        );
                        assert_eq!(
                            s.target(op, 0, 0, 0, formats),
                            target,
                            "{change:?} op={op}, slot={slot}, fmt={fmt}, backing={backing}"
                        );
                    }
                }
            }
        }
    }
}
