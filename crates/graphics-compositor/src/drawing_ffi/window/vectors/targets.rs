//! WindowServer draw vectors from tests/graphics/test_mfws.c at e1ab46e4.
use super::{Case, Input, Picture};
use crate::stage;
use std::{vec, vec::Vec};

pub(in super::super) fn cache<'a>([big]: [&'a Input; 1]) -> Vec<Case<'a>> {
    vec![
        Case::new(
            "big_cache upload",
            [0, 128, 64, 192],
            Picture {
                uv: [[0., 0., 1., 1.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                blend: 0,
                ..Picture::default()
            },
            [Some(big), None],
        ),
        Case::new(
            "big_cache hit",
            [64, 128, 128, 192],
            Picture {
                uv: [[0.25, 0.25, 0.75, 0.75], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                blend: 0,
                ..Picture::default()
            },
            [Some(big), None],
        ),
        Case::new(
            "big_cache mutate",
            [128, 128, 192, 192],
            Picture {
                uv: [[0., 0., 1., 1.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                blend: 0,
                ..Picture::default()
            },
            [Some(big), None],
        ),
    ]
}

pub(in super::super) fn dual_output<'a>([bgra]: [&'a Input; 1]) -> Vec<Case<'a>> {
    vec![
        Case::new(
            "xr2p dst replace",
            [0, 0, 32, 32],
            Picture {
                color: [0.6, 0.3, 0.2, 0.8],
                op: stage::COLOR,
                blend: 0,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "xr2p dst zero a",
            [32, 0, 64, 32],
            Picture {
                color: [0.5, 0.5, 0.5, 0.0],
                op: stage::COLOR,
                blend: 0,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "xr2p dst sover",
            [0, 32, 32, 64],
            Picture {
                color: [0.4, 0.2, 0.5, 0.5],
                op: stage::COLOR,
                blend: 1,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "xr2p dst tex wm",
            [32, 32, 64, 64],
            Picture {
                uv: [[0., 0., 64., 64.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                inputs: [stage::TEX, 0],
                blend: 1,
                write_mask: 9,
                ..Picture::default()
            },
            [Some(bgra), None],
        ),
    ]
}

pub(in super::super) fn distance<'a>([sdf_raw]: [&'a Input; 1]) -> Vec<Case<'a>> {
    vec![
        Case::new(
            "sdf_rim rect",
            [192, 64, 256, 128],
            Picture {
                uv: [[-1.2, -1.2, 1.2, 1.2], [0.; 4]],
                color: [0.9, 0.8, 0.3, 0.9],
                op: stage::SDF_RIM,
                inputs: [stage::REF, 0],
                hk: [
                    0.25, 1.0, 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0.,
                    0., 0., 0., 0., 0., 0., 0., 0., 0.,
                ],
                blend: 1,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "sdf_dkf glass",
            [192, 128, 256, 192],
            Picture {
                uv: [[0., 0., 1., 1.], [0.; 4]],
                color: [1.; 4],
                op: stage::SDF_DKF,
                inputs: [stage::TEX, 0],
                hk: [
                    6.0, 0.1, 0.5, 0.707, -0.707, 5.0, 0.15, 0.4, 0., 0., 1.0, 0.0, 3.0, 0.2, 0.3,
                    2.5, 0.2, 0.3, 1.0, 0., 0.9, 0.95, 1.0, 0.9, 0.4, 0.5, 0.7, 0.6,
                ],
                blend: 1,
                ..Picture::default()
            },
            [Some(sdf_raw), None],
        ),
    ]
}

pub(in super::super) fn single_output() -> Vec<Case<'static>> {
    vec![
        Case::new(
            "xr1p dst replace",
            [0, 0, 32, 32],
            Picture {
                color: [0.7, 0.3, 0.2, 1.0],
                op: stage::COLOR,
                blend: 0,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "xr1p dst zero a",
            [32, 0, 64, 32],
            Picture {
                color: [0.5, 0.5, 0.5, 0.0],
                op: stage::COLOR,
                blend: 0,
                ..Picture::default()
            },
            [None, None],
        ),
        Case::new(
            "xr1p dst sover",
            [0, 32, 64, 64],
            Picture {
                color: [0.4, 0.2, 0.5, 0.5],
                op: stage::COLOR,
                blend: 1,
                ..Picture::default()
            },
            [None, None],
        ),
    ]
}
