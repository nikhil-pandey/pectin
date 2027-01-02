//! WindowServer draw vectors from tests/graphics/test_mfws.c at e1ab46e4.
use super::{Case, Input, Picture};
use crate::stage;
use std::{vec, vec::Vec};
const BLEND_ADC: i32 = 8;
const BLEND_CDG: i32 = 5;
const BLEND_DRK: i32 = 7;
const BLEND_PLUS_DARKER: i32 = 3;
const TF_CM3NB: i32 = 7;
const TF_GAIN: i32 = 5;
const TF_LUMC: i32 = 1;
const TF_SDRN: i32 = 3;

pub(in super::super) fn operations<'a>(
    [rgba, bgra, bgra_lin, f16_raw]: [&'a Input; 4],
) -> Vec<Case<'a>> {
    vec![
        Case::new(
            "LRP rgba/bgra",
            [0, 0, 64, 64],
            Picture {
                uv: [[0., 0., 64., 64.]; 2],
                color: [1., 1., 1., 0.4],
                op: stage::LRP,
                inputs: [stage::TEX; 2],
                blend: 0,
                ..Picture::default()
            },
            [Some(rgba), Some(bgra)],
        ),
        Case::new(
            "ADD gggg/inv",
            [64, 0, 128, 64],
            Picture {
                uv: [[0., 0., 64., 64.]; 2],
                color: [1.; 4],
                op: stage::ADD,
                inputs: [stage::GGGG, stage::INV],
                blend: 0,
                ..Picture::default()
            },
            [Some(rgba), Some(bgra)],
        ),
        Case::new(
            "SPL cir",
            [128, 0, 192, 64],
            Picture {
                uv: [[-1., -1., 1., 1.], [0.; 4]],
                color: [0.2, 0.8, 0.4, 0.9],
                op: stage::SPL,
                inputs: [stage::CIR, 0],
                blend: 1,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "S1A sqr",
            [192, 0, 256, 64],
            Picture {
                uv: [[-1.2, -1.2, 1.2, 1.2], [0.; 4]],
                color: [0.9, 0.3, 0.1, 0.7],
                op: stage::S1A,
                inputs: [stage::SQR, 0],
                blend: 1,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "CM3NB aaa1",
            [0, 64, 64, 128],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::AAA1, 0],
                blend: 0,
                texfn: TF_CM3NB,
                tf: [0.7, 0.1, 0.2, 0.1, 0.8, 0.1, 0.2, 0.1, 0.6, 0., 0., 0.],
                ..Picture::default()
            },
            [Some(rgba), None],
        ),
        Case::new(
            "Bcdg",
            [64, 64, 128, 128],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [0.7; 4],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                blend: BLEND_CDG,
                ..Picture::default()
            },
            [Some(rgba), None],
        ),
        Case::new(
            "BLUR 4-tap bgra",
            [128, 64, 192, 128],
            Picture {
                uv: [[0., 0., 1., 1.], [0.; 4]],
                color: [1.; 4],
                op: stage::BLUR,
                inputs: [stage::TEX, 0],
                blend: 0,
                blur_off: [
                    -0.02, -0.02, 0.02, -0.02, -0.02, 0.02, 0.02, 0.02, 0., 0., 0., 0., 0., 0., 0.,
                    0.,
                ],
                blur_w: [0.25, 0.25, 0.25, 0.25, 0., 0., 0., 0.],
                blur_edr: 1.0,
                blur_taps: 4,
                blur_div_a: 1,
                ..Picture::default()
            },
            [Some(bgra_lin), None],
        ),
        Case::new(
            "BLUR 6-tap f16",
            [192, 64, 256, 128],
            Picture {
                uv: [[0., 0., 1., 1.], [0.; 4]],
                color: [1.; 4],
                op: stage::BLUR,
                inputs: [stage::TEX, 0],
                blend: 0,
                blur_off: [
                    -0.03, 0., 0.03, 0., 0., -0.03, 0., 0.03, -0.02, -0.02, 0.02, 0.02, 0., 0., 0.,
                    0.,
                ],
                blur_w: [0.2, 0.2, 0.15, 0.15, 0.15, 0.15, 0., 0.],
                blur_edr: 0.9,
                blur_taps: 6,
                ..Picture::default()
            },
            [Some(f16_raw), None],
        ),
        Case::new(
            "BLUR ds8 (16 taps, 4 signs)",
            [96, 48, 160, 112],
            Picture {
                uv: [[0., 0., 1., 1.], [0.; 4]],
                color: [1.; 4],
                op: stage::BLUR,
                inputs: [stage::TEX, 0],
                blend: 0,
                blur_off: [
                    0.01, 0.02, 0.03, 0.01, 0.02, 0.04, 0.05, 0.03, 0., 0., 0., 0., 0., 0., 0., 0.,
                ],
                blur_w: [0.0625, 0.0625, 0.0625, 0.0625, 0., 0., 0., 0.],
                blur_edr: 1.0,
                blur_taps: 4,
                blur_sym: 2,
                ..Picture::default()
            },
            [Some(bgra_lin), None],
        ),
        Case::new(
            "BLUR dsb2 (centre + 3 pairs)",
            [32, 32, 96, 96],
            Picture {
                uv: [[0., 0., 1., 1.], [0.; 4]],
                color: [1.; 4],
                op: stage::BLUR,
                inputs: [stage::TEX, 0],
                blend: 0,
                blur_off: [
                    0., 0., 0.02, 0., 0., 0.02, 0.03, 0.03, 0., 0., 0., 0., 0., 0., 0., 0.,
                ],
                blur_w: [0.1, 0.15, 0.15, 0.1, 0., 0., 0., 0.],
                blur_edr: 1.0,
                blur_taps: 4,
                blur_sym: 1,
                ..Picture::default()
            },
            [Some(f16_raw), None],
        ),
        Case::new(
            "RGBA matrix + bias",
            [32, 96, 96, 160],
            Picture {
                uv: [[0., 0., 1., 1.], [0.; 4]],
                color: [0.5, 0.25, 1., 0.5],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                texfn: stage::TF_CM4,
                hk: [
                    0., 0., 1., 0., 0., 0., 0., 1., 0., 1., 0., 0., 1., 0., 0., 0., -0.5, 0.25,
                    0.5, 0.75, 0., 0., 0., 0., 0., 0., 0., 0.,
                ],
                ..Picture::default()
            },
            [Some(bgra), None],
        ),
        Case::new(
            "Badc colour",
            [96, 32, 160, 96],
            Picture {
                color: [0.15, 0.9, 0.3, 0.6],
                op: stage::IMG,
                inputs: [stage::WHITE, 0],
                blend: BLEND_ADC,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "Bdrk colour",
            [160, 32, 224, 96],
            Picture {
                color: [0.3, 0.5, 0.1, 0.6],
                op: stage::IMG,
                inputs: [stage::WHITE, 0],
                blend: BLEND_DRK,
                ..Picture::default()
            },
            [None, None],
        ),
    ]
}

pub(in super::super) fn float_target<'a>([bgra]: [&'a Input; 1]) -> Vec<Case<'a>> {
    vec![
        Case::new(
            "f16 replace",
            [0, 0, 32, 32],
            Picture {
                color: [0.2, 0.4, 0.8, 1.0],
                op: stage::COLOR,
                blend: 0,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "f16 sover",
            [32, 0, 64, 32],
            Picture {
                color: [0.5, 0.25, 0.1, 0.5],
                op: stage::COLOR,
                blend: 1,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "f16 tex replace",
            [0, 32, 32, 64],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                blend: 0,
                ..Picture::default()
            },
            [Some(bgra), None],
        ),
        Case::new(
            "f16 plus-darker",
            [32, 32, 64, 64],
            Picture {
                color: [0.6, 0.5, 0.4, 0.8],
                op: stage::COLOR,
                blend: BLEND_PLUS_DARKER,
                ..Picture::default()
            },
            [None, None],
        ),
    ]
}

pub(in super::super) fn planes<'a>(
    [xr2p_bo, xr2p_cpu, xr1p, u16, sat, m8n, bgran, bgra]: [&'a Input; 8],
) -> Vec<Case<'a>> {
    vec![
        Case::new(
            "xr10_2p bo",
            [0, 0, 64, 64],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                blend: 1,
                ..Picture::default()
            },
            [Some(xr2p_bo), None],
        ),
        Case::new(
            "xr10_2p staged",
            [64, 0, 128, 64],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                blend: 1,
                ..Picture::default()
            },
            [Some(xr2p_cpu), None],
        ),
        Case::new(
            "xr10_1p",
            [128, 0, 192, 64],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                blend: 1,
                ..Picture::default()
            },
            [Some(xr1p), None],
        ),
        Case::new(
            "rgba16u",
            [192, 0, 256, 64],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                blend: 1,
                ..Picture::default()
            },
            [Some(u16), None],
        ),
        Case::new(
            "vblur basic",
            [0, 64, 64, 128],
            Picture {
                uv: [[0., 0., 1., 1.]; 2],
                color: [1.; 4],
                op: stage::VBLUR,
                inputs: [stage::TEX; 2],
                vb: [6.0, 0., 0., 0., 0., 0., 0., 1.0, 0., 0., 0., 0., 0., 0.],
                vb_edr: 1.0,
                blend: 0,
                ..Picture::default()
            },
            [Some(sat), Some(m8n)],
        ),
        Case::new(
            "vblur div2+fill",
            [64, 64, 128, 128],
            Picture {
                uv: [[0., 0., 1., 1.]; 2],
                color: [1.; 4],
                op: stage::VBLUR,
                inputs: [stage::TEX; 2],
                vb: [
                    5.137, 0., 2.0, 0.05, 0., 0., 0.1, 0.7, 4.23, 0.3, 0.2, 0.25, 0., 0.,
                ],
                vb_edr: 0.9,
                blend: 0,
                ..Picture::default()
            },
            [Some(sat), Some(bgran)],
        ),
        Case::new(
            "chain dst seed",
            [128, 64, 192, 128],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                blend: 0,
                ..Picture::default()
            },
            [Some(bgra), None],
        ),
        Case::new(
            "chain dst lumc",
            [128, 64, 192, 128],
            Picture {
                color: [1., 1., 1., 0.6],
                op: stage::IMG,
                inputs: [stage::DST, 0],
                texfn: TF_LUMC,
                tf: [0.1, -0.2, 0.9, 0.05, 0., 0., 0., 0., 0., 0., 0., 0.],
                blend: 0,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "chain dst gain",
            [128, 64, 192, 128],
            Picture {
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::DST, 0],
                texfn: TF_GAIN,
                tf: [0.85, 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0.],
                blend: 0,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "chain dst sdrn",
            [128, 64, 192, 128],
            Picture {
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::DST, 0],
                texfn: TF_SDRN,
                tf: [0.8, 1.0, 0., 0., 0., 0., 0., 0., 0., 0., 0., 0.],
                blend: 0,
                ..Picture::default()
            },
            [None, None],
        ),
    ]
}
