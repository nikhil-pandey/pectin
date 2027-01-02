//! QuartzCore's generic fragment description and the corresponding tokens
//! in specialized shader names. Translated from graphics/metal/device.m and
//! graphics/compositor/{fragment_blend,fragment_inputs,image_inputs}.h at 3635872.
#![forbid(unsafe_code)]

pub(crate) mod blend;

use crate::draw::{Blend, Fragment, Operation, Texture};
use crate::window::{Raster, Reads};

// ImageFunction number and name in RV_IN_* order, starting at RV_IN_SRC.
const IMAGES: [(u8, &[u8; 3]); 25] = [
    (0, b"src"),
    (1, b"xrg"),
    (2, b"sar"),
    (3, b"sxr"),
    (6, b"ara"),
    (7, b"arx"),
    (24, b"red"),
    (38, b"grn"),
    (39, b"blu"),
    (25, b"alp"),
    (32, b"inv"),
    (33, b"sa1"),
    (34, b"sr1"),
    (35, b"srg"),
    (46, b"dfr"),
    (47, b"dfa"),
    (8, b"blk"),
    (37, b"wht"),
    (23, b"clr"),
    (9, b"sqr"),
    (10, b"cir"),
    (14, b"rrg"),
    (19, b"ref"),
    (20, b"rsd"),
    (42, b"dst"),
];

pub(crate) fn image_function(function: u32) -> Option<u8> {
    IMAGES
        .iter()
        .position(|&(id, _)| function == u32::from(id))
        .map(|n| (n + 1) as u8)
}

pub(crate) fn image_name(name: &[u8]) -> Option<u8> {
    let prefix = name.get(..3)?;
    IMAGES
        .iter()
        .position(|&(_, token)| token == prefix)
        .map(|n| (n + 1) as u8)
}

const BLENDS: [(u8, &[u8; 3], Blend); 6] = [
    (43, b"vcm", Blend::Vcm),
    (58, b"dfu", Blend::Sdf),
    (32, b"cdg", Blend::Dodge),
    (30, b"drk", Blend::Darken),
    (61, b"adc", Blend::Add),
    (26, b"pld", Blend::PlusDarker),
];

pub(crate) fn blend_function(function: u32) -> Blend {
    BLENDS
        .iter()
        .find(|&&(id, _, _)| function == u32::from(id))
        .map_or(Blend::None, |&(_, _, blend)| blend)
}

pub(crate) fn blend_name(name: &[u8]) -> Blend {
    BLENDS
        .iter()
        .find(|&&(_, token, _)| token == name)
        .map_or(Blend::None, |&(_, _, blend)| blend)
}

// Check only the active records. Later texture binding may see an updated
// configuration, so the AIR routing result must not cache the descriptor.
pub(crate) fn requires_air(count: u8, read: impl Fn(usize) -> u8) -> bool {
    (0..usize::from(count.min(2))).any(|i| matches!(read(i), 11 | 18 | 21))
}

#[repr(C)]
pub(crate) struct Configuration {
    pub texture: u8,
    pub blend: u8,
    pub count: u8,
    pub images: [u8; 2],
    pub pipeline_blend: bool,
    pub ignore_color: bool,
    pub configured: bool,
    pub half_source: bool,
    pub half_target: bool,
    pub float_output: bool,
    pub matrix_available: bool,
    pub mapped_size: [usize; 2],
}

#[repr(C)]
pub(crate) struct Stage {
    pub raster: Raster,
    pub reads: Reads,
    pub ignore_color: bool,
    pub missing_matrix: bool,
}

struct Generic {
    raster: Raster,
    ignore_color: bool,
}

impl Configuration {
    fn apply_blend(&self, raster: &mut Raster) -> bool {
        let blend = blend_function(self.blend.into());
        raster.plus_darker = blend == Blend::PlusDarker;
        raster.blend = if raster.plus_darker { 0 } else { blend as i32 };

        // Replace framebuffer fetch with the equivalent Porter-Duff factors
        // only when the original pipeline does not already blend.
        if !self.pipeline_blend && (1..=11).contains(&self.blend) {
            const FACTORS: [(u8, u8); 11] = [
                (1, 0),
                (0, 1),
                (1, 5),
                (8, 0),
                (9, 0),
                (8, 5),
                (9, 1),
                (0, 4),
                (0, 5),
                (9, 4),
                (9, 5),
            ];
            raster.blending = self.blend != 1;
            if raster.blending {
                let (src, dst) = FACTORS[usize::from(self.blend - 1)];
                raster.state = [src, dst, 0, src, dst, 0];
            }
        }
        self.blend <= 11 || self.blend == 63 || blend != Blend::None
    }

    fn image(&self, result: &mut Generic) -> Option<Operation> {
        let first = image_function(self.images[0].into())?;
        let raster = &mut result.raster;
        let mut texture = None;
        let mut ignore = false;
        let operation = match (self.texture, self.count) {
            (1 | 3, 1) => {
                ignore = self.texture == 1;
                Operation::Image
            }
            (53, 1) => Operation::Vcm,
            (5 | 6 | 7 | 10 | 14 | 15 | 52 | 56, 2) => {
                raster.input[1] = image_function(self.images[1].into())?.into();
                match self.texture {
                    5 => Operation::Mua,
                    6 => Operation::M1a,
                    7 => Operation::Lerp,
                    10 => Operation::Add,
                    14 => Operation::Pnc,
                    15 => Operation::Bds,
                    52 => Operation::Bvc,
                    _ => {
                        texture = Some(Texture::Mix);
                        Operation::Image
                    }
                }
            }
            (function, 1) => {
                texture = Some(match function {
                    11 => Texture::SourceAlpha,
                    12 => Texture::InverseSourceAlpha,
                    18 => Texture::Matrix3,
                    19 | 20 => Texture::Matrix3Bias,
                    22 => Texture::Matrix4,
                    56 => Texture::Mix,
                    57 => Texture::Curve,
                    60 => Texture::Fill,
                    68 => Texture::Highlight,
                    91 => Texture::Rim,
                    103 => Texture::Gain,
                    104 => Texture::Normalize,
                    _ => return None,
                });
                // The single-image forms explicitly omit the second stage.
                // A mix consumes this as transparent black.
                if matches!(function, 20 | 56 | 57 | 104) {
                    raster.input[1] = 0;
                }
                ignore = matches!(function, 18 | 19 | 22);
                Operation::Image
            }
            _ => return None,
        };
        raster.input[0] = first.into();
        if let Some(texture) = texture {
            raster.texture = texture as i32;
        }
        result.ignore_color |= ignore;
        Some(operation)
    }

    fn configure(&self, raster: Raster) -> Generic {
        let mut result = Generic {
            raster,
            ignore_color: self.ignore_color,
        };
        let fragment = if !self.apply_blend(&mut result.raster) {
            Fragment::Skip
        } else if self.texture == 13 && self.count == 0 {
            result.raster.operation = Operation::Image as i32;
            result.raster.input[0] = 18; // RV_IN_WHT
            result.raster.texture = Texture::Premultiply as i32;
            Fragment::Quartz
        } else if self.texture == 0 || self.count == 0 {
            Fragment::Color
        } else if let Some(operation) = self.image(&mut result) {
            result.raster.operation = operation as i32;
            Fragment::Quartz
        } else {
            Fragment::Skip
        };
        result.raster.fragment = fragment as i32;
        result
    }

    // _rvDraw: in device.m at d62631b. Resolve the generic shader first.
    // Its operation and blend factors determine which resources will be read.
    pub(crate) fn stage(&self, mut raster: Raster) -> Stage {
        let mut ignore_color = self.ignore_color;
        if raster.fragment == Fragment::Generic as i32 {
            if self.configured {
                let generic = self.configure(raster);
                raster = generic.raster;
                ignore_color = generic.ignore_color;
            } else if self.mapped_size.iter().any(|&dimension| dimension > 1) {
                raster.fragment = Fragment::Texture as i32;
            } else {
                raster.fragment = Fragment::Color as i32;
            }
        }
        Stage {
            reads: raster.reads(
                self.half_source,
                self.half_target,
                self.float_output,
                ignore_color,
            ),
            missing_matrix: raster.texture == Texture::Matrix4 as i32 && !self.matrix_available,
            raster,
            ignore_color,
        }
    }
}
