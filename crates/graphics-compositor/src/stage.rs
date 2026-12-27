//! WindowServer fragment shorthands and stage selection from mfws.h.
#![forbid(unsafe_code)]

const COLOR: i32 = 0;
const IMG: i32 = 1;
const MUA: i32 = 2;
const M1A: i32 = 3;
const SHADOW: i32 = 4;
const PNC: i32 = 5;
const BDS: i32 = 6;
const GLASS: i32 = 7;
const BVC: i32 = 8;
const LRP: i32 = 10;
const ADD: i32 = 11;
const BLUR: i32 = 14;
const VBLUR: i32 = 15;
const COPY_CLAMP: i32 = 19;
const GLASS_TEX: i32 = 20;
const CS_CAP_DS: i32 = 21;
const CS_BLUR: i32 = 22;
const HDR_BACKDROP_QUARTER: i32 = 23;

const TEX: i32 = 0;
const AAAA: i32 = 2;
const WHITE: i32 = 6;
const INPUT_COUNT: i32 = 25;
const TF_MIX: i32 = 4;
const TF_CMA: i32 = 6;
const TF_CM4: i32 = 8;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Stages {
    op: i32,
    inputs: [i32; 2],
    count: i32,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Stages>() == 16 && align_of::<Stages>() == 4);
    assert!(offset_of!(Stages, op) == 0);
    assert!(offset_of!(Stages, inputs) == 4);
    assert!(offset_of!(Stages, count) == 12);
};

pub fn normalise(
    fs: i32,
    op: i32,
    inputs: [i32; 2],
    texfn: i32,
    taps: i32,
    symmetry: i32,
) -> Option<Stages> {
    let (op, mut inputs) = match fs {
        0 if (COLOR..=HDR_BACKDROP_QUARTER).contains(&op) => (op, inputs),
        1 => (COLOR, [0, 0]),
        2 => (IMG, [TEX, 0]),
        3 => (IMG, [AAAA, 0]),
        4 => (MUA, [TEX, AAAA]),
        5 => (SHADOW, [TEX, 0]),
        _ => return None,
    };
    if !(0..=TF_CM4).contains(&texfn) || (texfn != 0 && op != IMG) {
        return None;
    }
    match op {
        BLUR => {
            if !(1..=8).contains(&taps) || !(0..=2).contains(&symmetry) {
                return None;
            }
            inputs[0] = TEX;
        }
        VBLUR => {
            if !matches!(inputs[1], TEX | WHITE) {
                return None;
            }
            inputs[0] = TEX;
        }
        COPY_CLAMP | CS_CAP_DS | CS_BLUR | HDR_BACKDROP_QUARTER => inputs[0] = TEX,
        GLASS_TEX => {
            if !matches!(inputs[0], TEX | WHITE) {
                return None;
            }
            inputs[1] = TEX;
        }
        _ => {}
    }
    let count = match op {
        COLOR | GLASS => 0,
        MUA | M1A | PNC | BDS | BVC | LRP | ADD | VBLUR | GLASS_TEX => 2,
        IMG if texfn == TF_CMA => 0,
        IMG if texfn == TF_MIX => 2,
        _ => 1,
    };
    inputs[count..].fill(0);
    inputs
        .iter()
        .all(|i| (0..INPUT_COUNT).contains(i))
        .then_some(Stages {
            op,
            inputs,
            count: count as i32,
        })
}

// Metal blend factors to V3D_BLEND_FACTOR_* from Mesa's v3d_packet.xml.
pub fn factor(value: i32) -> i32 {
    const MAP: [i32; 11] = [0, 1, 2, 3, 6, 7, 4, 5, 8, 9, 14];
    MAP.get(value as usize).copied().unwrap_or(-1)
}

pub fn mode(value: i32) -> i32 {
    match value {
        0..=2 => value, // add, subtract, reverse subtract
        _ => -1,
    }
}

impl Stages {
    pub const INVALID: Self = Self {
        op: 0,
        inputs: [0, 0],
        count: -1,
    };
}
