//! WindowServer draw vectors from tests/graphics/test_mfws.c at e1ab46e4.
use super::{Case, Input, Picture};
use crate::stage;
use std::{vec, vec::Vec};
const BLEND_PLUS_DARKER: i32 = 3;
const BLEND_VCM: i32 = 4;
const TF_CM3: i32 = 2;
const TF_GAIN: i32 = 5;
const TF_LUMC: i32 = 1;
const TF_SDRN: i32 = 3;

pub(in super::super) fn inputs<'a>([rgba, bgra, rg, r8]: [&'a Input; 4]) -> Vec<Case<'a>> {
    vec![
        Case::new(
            "XRG rgba8",
            [20, 300, 84, 364],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [0.8; 4],
                op: stage::IMG,
                inputs: [stage::XRG, 0],
                blend: 1,
                ..Picture::default()
            },
            [Some(rgba), None],
        ),
        Case::new(
            "SXR rgba8",
            [340, 390, 404, 454],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::SXR, 0],
                blend: 0,
                ..Picture::default()
            },
            [Some(rgba), None],
        ),
        Case::new(
            "SAR bgra8",
            [420, 390, 484, 454],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::SAR, 0],
                blend: 0,
                ..Picture::default()
            },
            [Some(bgra), None],
        ),
        Case::new(
            "ARA rgba8",
            [420, 200, 484, 264],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::ARA, 0],
                blend: 0,
                ..Picture::default()
            },
            [Some(rgba), None],
        ),
        Case::new(
            "ARX rgba8",
            [340, 200, 404, 264],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::ARX, 0],
                blend: 0,
                ..Picture::default()
            },
            [Some(rgba), None],
        ),
        Case::new(
            "RRRG rg8 linear",
            [100, 300, 164, 364],
            Picture {
                uv: [[0., 0., 1., 1.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::RRRG, 0],
                blend: 1,
                ..Picture::default()
            },
            [Some(rg), None],
        ),
        Case::new(
            "GGGG rg8 linear",
            [420, 300, 484, 364],
            Picture {
                uv: [[0., 0., 1., 1.], [0.; 4]],
                color: [1., 0.5, 0.25, 1.],
                op: stage::IMG,
                inputs: [stage::GGGG, 0],
                blend: 1,
                ..Picture::default()
            },
            [Some(rg), None],
        ),
        Case::new(
            "RRRR r8 replace",
            [180, 300, 244, 364],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [1., 0.5, 0.25, 1.],
                op: stage::IMG,
                inputs: [stage::RRRR, 0],
                blend: 0,
                ..Picture::default()
            },
            [Some(r8), None],
        ),
        Case::new(
            "CIR",
            [260, 300, 324, 364],
            Picture {
                uv: [[-1., -1., 1., 1.], [0.; 4]],
                color: [0., 0., 1., 1.],
                op: stage::IMG,
                inputs: [stage::CIR, 0],
                blend: 1,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "SQR",
            [340, 300, 404, 364],
            Picture {
                uv: [[-1.2, -1.2, 1.2, 1.2], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::SQR, 0],
                blend: 1,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "blend dst*src.a",
            [20, 390, 84, 454],
            Picture {
                uv: [[0.; 4]; 2],
                color: [0., 0., 0., 0.5],
                op: stage::COLOR,
                inputs: [0; 2],
                blend: 2,
                blend_state: [0, 4, 0, 0, 4, 0],
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "write mask R|A",
            [100, 390, 164, 454],
            Picture {
                uv: [[0.; 4]; 2],
                color: [0.2, 0.9, 0.4, 1.],
                op: stage::COLOR,
                inputs: [0; 2],
                blend: 0,
                blend_state: [0; 6],
                write_mask: 8 | 1,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "MUA alp/SQR",
            [180, 390, 244, 454],
            Picture {
                uv: [[0., 0., 64., 64.], [-1.1, -1.1, 1.1, 1.1]],
                color: [0., 1., 0., 1.],
                op: stage::MUA,
                inputs: [stage::AAAA, stage::SQR],
                blend: 1,
                ..Picture::default()
            },
            [Some(r8), None],
        ),
        Case::new(
            "SHADOW bgra",
            [260, 390, 324, 454],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [1.; 4],
                op: stage::SHADOW,
                inputs: [stage::TEX, 0],
                blend: 1,
                ..Picture::default()
            },
            [Some(bgra), None],
        ),
    ]
}

pub(in super::super) fn blends<'a>(
    [rgba_n, bgra, rgba, f16, xr, cpu, pbo]: [&'a Input; 7],
) -> Vec<Case<'a>> {
    vec![
        Case::new(
            "bg (rgba replace)",
            [300, 110, 620, 238],
            Picture {
                uv: [[0., 0., 1., 1.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                ..Picture::default()
            },
            [Some(rgba_n), None],
        ),
        Case::new(
            "PNC sqr/cir",
            [300, 110, 364, 174],
            Picture {
                uv: [[-1.2, -1.2, 1.2, 1.2], [-1., -1., 1., 1.]],
                color: [0.2, 0.1, 0., 0.6],
                op: stage::PNC,
                inputs: [stage::SQR, stage::CIR],
                blend: 1,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "BDS cir/tex",
            [380, 110, 444, 174],
            Picture {
                uv: [[-1., -1., 1., 1.], [0., 0., 64., 64.]],
                color: [1.; 4],
                op: stage::BDS,
                inputs: [stage::CIR, stage::TEX],
                blend: 1,
                ..Picture::default()
            },
            [None, Some(bgra)],
        ),
        Case::new(
            "IMG dst*col",
            [460, 110, 524, 174],
            Picture {
                color: [0.5, 1., 0.25, 0.75],
                op: stage::IMG,
                inputs: [stage::DST, 0],
                blend: 1,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "VCM sqr",
            [540, 110, 604, 174],
            Picture {
                uv: [[-1.2, -1.2, 1.2, 1.2], [0.; 4]],
                color: [1., 1., 1., 0.9],
                op: stage::VCM,
                inputs: [stage::SQR, 0],
                blend: 1,
                vcm_ok: 1,
                vcm: [
                    0.8, 0.1, 0.1, 0., 0.1, 0.8, 0.1, 0., 0.1, 0.1, 0.8, 0., 0., 0., 0., 1., 0.05,
                    0.05, 0.05, 0.,
                ],
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "BVC cir/tex",
            [300, 174, 364, 238],
            Picture {
                uv: [[-1., -1., 1., 1.], [0., 0., 64., 64.]],
                color: [1.; 4],
                op: stage::BVC,
                inputs: [stage::CIR, stage::TEX],
                blend: 1,
                vcm_ok: 1,
                vcm: [
                    0.8, 0.1, 0.1, 0., 0.1, 0.8, 0.1, 0., 0.1, 0.1, 0.8, 0., 0., 0., 0., 1., 0.05,
                    0.05, 0.05, 0.,
                ],
                vcm_p: [0.9, 1.],
                ..Picture::default()
            },
            [None, Some(bgra)],
        ),
        Case::new(
            "plus-darker",
            [380, 174, 444, 238],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [0.8; 4],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                blend: BLEND_PLUS_DARKER,
                ..Picture::default()
            },
            [Some(bgra), None],
        ),
        Case::new(
            "Bvcm",
            [460, 174, 524, 238],
            Picture {
                color: [0.5; 4],
                op: stage::COLOR,
                blend: BLEND_VCM,
                bvcm_ok: 1,
                bvcm: [
                    0.8, 0.1, 0.1, 0., 0.1, 0.8, 0.1, 0., 0.1, 0.1, 0.8, 0., 0., 0., 0., 1., 0.05,
                    0.05, 0.05, 0.,
                ],
                bvcm_p: [0.8, 0.],
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "blend max/min",
            [540, 174, 604, 238],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                blend: 2,
                blend_state: [1, 1, 4, 1, 1, 3],
                ..Picture::default()
            },
            [Some(bgra), None],
        ),
        Case::new(
            "LUMC",
            [480, 20, 544, 84],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [1., 1., 1., 0.7],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                blend: 1,
                texfn: TF_LUMC,
                tf: [0.5, -0.2, 0.6, 0.05, 0., 0., 0., 0., 0., 0., 0., 0.],
                ..Picture::default()
            },
            [Some(rgba), None],
        ),
        Case::new(
            "CM3",
            [560, 20, 624, 84],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [1., 1., 1., 0.8],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                blend: 1,
                texfn: TF_CM3,
                tf: [0.5, 0.2, 0.1, 0.2, 0.6, 0.1, 0.1, 0.1, 0.7, 0.05, 0., 0.02],
                ..Picture::default()
            },
            [Some(bgra), None],
        ),
        Case::new(
            "MIX tex/dst",
            [340, 390, 404, 454],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::TEX, stage::DST],
                blend: 1,
                texfn: stage::TF_MIX,
                tf: [0.25, 0.5, 0.75, 0.5, 0., 0., 0., 0., 0., 0., 0., 0.],
                ..Picture::default()
            },
            [Some(bgra), None],
        ),
        Case::new(
            "SDRN",
            [420, 390, 484, 454],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                blend: 1,
                texfn: TF_SDRN,
                tf: [0.6, 1., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0.],
                ..Picture::default()
            },
            [Some(rgba), None],
        ),
        Case::new(
            "GLASS",
            [500, 390, 564, 454],
            Picture {
                uv: [[-40., -40., 40., 40.], [0.; 4]],
                color: [1.; 4],
                op: stage::GLASS,
                blend: 1,
                glass: [30., 25., 8.],
                glass_ok: 1,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "RRG",
            [570, 390, 634, 454],
            Picture {
                uv: [[-1.5, -1.5, 1.5, 1.5], [0.; 4]],
                color: [0., 0., 0., 0.8],
                op: stage::IMG,
                inputs: [stage::RRG, 0],
                blend: 1,
                st: [
                    [0.1, -0.2, 0.3, -0.1, 0.05, 1.2, 0.3, 0., 0., 0., 0., 0.],
                    [0.; 12],
                ],
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "MUA wht/RSD",
            [300, 240, 364, 288],
            Picture {
                uv: [[0., 0., 1., 1.], [-1.2, -1.2, 1.2, 1.2]],
                color: [1., 0.5, 0., 1.],
                op: stage::MUA,
                inputs: [stage::WHITE, stage::RSD],
                blend: 1,
                st: [[0.; 12], [0.8, 0.5, 0., 0., 0., 0., 0., 0., 0., 0., 0., 0.]],
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "fp16 tex",
            [380, 240, 444, 288],
            Picture {
                uv: [[0., 0., 64., 48.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                ..Picture::default()
            },
            [Some(f16), None],
        ),
        Case::new(
            "XR10 tex",
            [460, 240, 524, 288],
            Picture {
                uv: [[0., 0., 64., 48.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::XRG, 0],
                ..Picture::default()
            },
            [Some(xr), None],
        ),
        Case::new(
            "GAIN",
            [20, 120, 84, 184],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                blend: 1,
                texfn: TF_GAIN,
                tf: [1.4, 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0.],
                ..Picture::default()
            },
            [Some(rgba), None],
        ),
        Case::new(
            "CMA",
            [100, 120, 164, 184],
            Picture {
                color: [0.8, 0.4, 0.2, 0.5],
                op: stage::IMG,
                blend: 1,
                texfn: stage::TF_CMA,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "staged cpu tex",
            [180, 120, 244, 184],
            Picture {
                uv: [[0., 0., 1., 1.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                blend: 0,
                ..Picture::default()
            },
            [Some(cpu), None],
        ),
        Case::new(
            "bo_offset tex",
            [540, 240, 604, 288],
            Picture {
                uv: [[0., 0., 64., 48.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                blend: 0,
                ..Picture::default()
            },
            [Some(pbo), None],
        ),
    ]
}

pub(in super::super) fn extended<'a>([rgba, bgra]: [&'a Input; 2]) -> Vec<Case<'a>> {
    vec![
        Case::new(
            "xr10 colour sover",
            [0, 0, 32, 32],
            Picture {
                color: [0.2, 0.4, 0.6, 0.5],
                op: stage::COLOR,
                blend: 1,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "xr10 tex state",
            [32, 0, 64, 32],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                blend: 2,
                blend_state: [4, 5, 0, 1, 5, 0],
                ..Picture::default()
            },
            [Some(rgba), None],
        ),
        Case::new(
            "xr10 wmask R|B",
            [0, 32, 32, 64],
            Picture {
                color: [1., 0., 0.5, 1.],
                op: stage::COLOR,
                write_mask: 8 | 2,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "xr10 plus-darker",
            [32, 32, 64, 64],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [0.9; 4],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                blend: BLEND_PLUS_DARKER,
                ..Picture::default()
            },
            [Some(bgra), None],
        ),
    ]
}
