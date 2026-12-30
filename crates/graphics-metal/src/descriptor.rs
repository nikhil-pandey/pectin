//! Texture descriptors and view compatibility from graphics/metal/device.m at da19de3.
//! Use MTLTextureType values from MTLTexture.h. The device maps its internal RV_TEX_*
//! values to and from Metal at the native boundary.
#![forbid(unsafe_code)]

use crate::capabilities::MULTISAMPLE_COUNT;

pub(crate) const D1: usize = 0;
pub(crate) const D1_ARRAY: usize = 1;
pub(crate) const D2: usize = 2;
pub(crate) const D2_ARRAY: usize = 3;
const MULTISAMPLE: usize = 4;
pub(crate) const CUBE: usize = 5;
pub(crate) const CUBE_ARRAY: usize = 6;
pub(crate) const D3: usize = 7;
const MULTISAMPLE_ARRAY: usize = 8;

pub(crate) fn normalize_swizzle(swizzle: u32) -> u32 {
    if swizzle == 0x05040302 {
        0
    } else if swizzle.to_le_bytes().iter().any(|&channel| channel > 5) {
        u32::MAX
    } else {
        swizzle
    }
}

pub(crate) fn supports_blocks(kind: usize, pvrtc: bool) -> bool {
    matches!(kind, D2 | CUBE) || (!pvrtc && matches!(kind, D2_ARRAY | CUBE_ARRAY))
}

#[repr(C)]
pub(crate) struct Descriptor {
    pub kind: usize,
    pub depth: usize,
    pub array_length: usize,
    pub samples: usize,
    pub format: usize,
    pub levels: usize,
    pub iosurface: bool,
    pub compositor: bool,
    pub window_server: bool,
    pub compressed: bool,
    pub texel_format: bool,
    pub pvrtc: bool,
}

#[repr(u32)]
pub(crate) enum Refusal {
    None,
    MultisampleArray,
    CompositorSamples,
    SampleCount,
    TypeSamples,
    MultisampleLevels,
    BlockFormat,
    UnsupportedType,
    SurfaceType,
    Depth,
    ArrayLength,
    SurfaceFormat,
    UnknownFormat,
}

#[repr(C)]
pub(crate) struct Check {
    pub refusal: Refusal,
    pub check_pvrtc: bool,
    pub check_swizzle: bool,
}

impl Descriptor {
    fn known_format(&self) -> bool {
        if self.compressed {
            return !self.iosurface;
        }
        match self.format {
            505 => self.iosurface && self.window_server,
            500 | 502 | 503 | 543 | 550 | 551 => self.iosurface,
            1
            | 10..=14
            | 20
            | 22..=25
            | 30..=34
            | 40..=43
            | 240
            | 241
            | 501
            | 562
            | 53..=55
            | 60
            | 62..=65
            | 70..=75
            | 80
            | 81
            | 84
            | 90..=94
            | 554
            | 555
            | 250
            | 252
            | 253
            | 255
            | 260
            | 103..=105
            | 110
            | 112..=115
            | 552
            | 553
            | 123..=125 => true,
            _ => false,
        }
    }

    // Keep the first refusal and ask for optional selectors only at the same
    // points as the device. PVRTC shape takes precedence over type/depth,
    // and a bad swizzle takes precedence over an unknown pixel format.
    pub(crate) fn check(&self) -> Check {
        let mut check = Check {
            refusal: Refusal::None,
            check_pvrtc: false,
            check_swizzle: false,
        };
        check.refusal = if self.kind == MULTISAMPLE_ARRAY {
            Refusal::MultisampleArray
        } else if (self.kind == MULTISAMPLE || self.samples > 1) && self.compositor {
            Refusal::CompositorSamples
        } else if self.kind == MULTISAMPLE && self.samples != MULTISAMPLE_COUNT {
            Refusal::SampleCount
        } else if self.kind != MULTISAMPLE && self.samples > 1 {
            Refusal::TypeSamples
        } else if self.kind == MULTISAMPLE && self.levels > 1 {
            Refusal::MultisampleLevels
        } else if self.texel_format && !supports_blocks(self.kind, self.pvrtc) {
            Refusal::BlockFormat
        } else {
            check.check_pvrtc = self.pvrtc;
            if self.kind > D3 {
                Refusal::UnsupportedType
            } else if self.iosurface && self.kind != D2 {
                Refusal::SurfaceType
            } else if self.depth > 1 && self.kind != D3 {
                Refusal::Depth
            } else if self.array_length > 1
                && !matches!(self.kind, D1_ARRAY | D2_ARRAY | CUBE_ARRAY)
            {
                Refusal::ArrayLength
            } else {
                check.check_swizzle = true;
                if self.known_format() {
                    Refusal::None
                } else if (500..=551).contains(&self.format) {
                    Refusal::SurfaceFormat
                } else {
                    Refusal::UnknownFormat
                }
            }
        };
        check
    }
}

#[repr(C)]
pub(crate) struct Limits {
    pub dimension: usize,
    pub dimension_2d: usize,
    pub dimension_3d: usize,
    pub layers: usize,
}

#[repr(C)]
pub(crate) struct SizeCheck {
    pub dimension: usize,
    pub layers: usize,
}

impl Limits {
    // Use the limits the device publishes to clients. A dimension failure
    // precedes the layer check, even if the two limits have the same value.
    pub(crate) fn check(
        &self,
        kind: usize,
        width: usize,
        height: usize,
        depth: usize,
        layers: usize,
    ) -> SizeCheck {
        let limit = match kind {
            D3 => self.dimension_3d,
            D2 | D2_ARRAY => self.dimension_2d,
            _ => self.dimension,
        };
        let too_large = width > limit || height > limit || (kind == D3 && depth > limit);
        SizeCheck {
            dimension: if too_large { limit } else { 0 },
            layers: if !too_large && layers > self.layers {
                self.layers
            } else {
                0
            },
        }
    }
}
