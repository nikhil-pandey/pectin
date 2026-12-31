//! IOSurface plane layout from newTextureWithDescriptor:iosurface:plane: in
//! graphics/metal/device.m. The device owns the lock and all mapping pointers.

use super::Image;

/// Sampling description for packed and two-plane Y'CbCr textures. The Metal
/// format selects component order. The IOSurface carries the range and matrix.
#[repr(C)]
pub(crate) struct Ycc {
    pub kr: f32,
    pub kb: f32,
    pub order: u8,
    pub raw: bool,
    pub full: bool,
    pub unknown_matrix: bool,
}

impl Ycc {
    pub fn describe(format: usize, surface_format: u32) -> Self {
        let order = match format {
            240 | 501 => 2,
            241 | 562 => 1,
            505 | 543 if surface_format == u32::from_be_bytes(*b"x420") => 3,
            500 | 502 | 503 => 3,
            _ => 0,
        };
        Self {
            kr: 0.299,
            kb: 0.114,
            order,
            raw: order != 0 && matches!(format, 240 | 241 | 543),
            full: false,
            unknown_matrix: false,
        }
    }

    /// Core Animation uses the same Metal format for video and full range.
    /// Missing and unknown matrix names retain the BT.601 coefficients.
    pub fn with_matrix(mut self, surface_format: u32, name: Option<&[u8]>) -> Self {
        self.full = matches!(
            &surface_format.to_be_bytes(),
            b"yuvf" | b"420f" | b"422f" | b"444f"
        );
        match name {
            Some(b"ITU_R_709_2") => (self.kr, self.kb) = (0.2126, 0.0722),
            Some(b"SMPTE_240M_1995") => (self.kr, self.kb) = (0.212, 0.087),
            Some(b"ITU_R_2020") => (self.kr, self.kb) = (0.2627, 0.0593),
            None | Some(b"ITU_R_601_4") => {}
            Some(_) => self.unknown_matrix = true,
        }
        self
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Plane {
    pub width: usize,
    pub height: usize,
    pub pitch: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Extent {
    pub width: usize,
    pub height: usize,
}

impl Plane {
    fn contains(self, crop: Extent) -> bool {
        crop.width != 0
            && crop.height != 0
            && crop.width <= self.width
            && crop.height <= self.height
    }

    /// AIR addresses the whole buffer with a 32-bit offset and fetches aligned
    /// words even for R16Unorm luma. Include the padding outside the crop.
    pub fn x420(
        self,
        root: usize,
        base: usize,
        allocation: usize,
        element: usize,
        bpp: usize,
        crop: Extent,
    ) -> bool {
        let Some(offset) = base.checked_sub(root) else {
            return false;
        };
        root != 0
            && self.contains(crop)
            && element == bpp
            && bpp != 0
            && self.pitch != 0
            && self.pitch.is_multiple_of(4)
            && self.width <= self.pitch / bpp
            && allocation <= u32::MAX as usize
            && offset.is_multiple_of(4)
            && offset < allocation
            && self.height <= (allocation - offset) / self.pitch
    }

    pub fn image(self, allocation: usize, bpp: usize, planes: usize) -> Image {
        let pitch = if self.pitch != 0 {
            self.pitch
        } else {
            self.width.wrapping_mul(bpp)
        };
        let bytes = if planes > 1 || allocation == 0 {
            pitch.wrapping_mul(self.height)
        } else {
            allocation
        };
        Image { pitch, bytes }
    }

    /// A pooled surface may be larger than the texture. Only the normalized
    /// sampling extent changes. Pitch and allocation still cover the full plane.
    pub fn crop(self, requested: Extent) -> Extent {
        if self.contains(requested) {
            requested
        } else {
            Extent {
                width: self.width,
                height: self.height,
            }
        }
    }
}

#[repr(u8)]
#[derive(Clone, Copy)]
pub(crate) enum Second {
    None,
    Alpha,
    Chroma8,
    Chroma16,
}

impl Second {
    pub fn select(planes: usize, index: usize, format: usize, order: u8) -> Self {
        if planes < 2 || index != 0 {
            return Self::None;
        }
        match (order, format) {
            (3, 505 | 543) => Self::Chroma16,
            (3, _) => Self::Chroma8,
            (_, 550 | 551) => Self::Alpha,
            _ => Self::None,
        }
    }

    pub fn image(self, first: Plane, crop: Extent, second: Plane) -> Option<(usize, Extent)> {
        let chroma = match self {
            Self::None => return None,
            Self::Alpha => {
                if second.width != first.width
                    || second.height != first.height
                    || second.pitch < first.width
                {
                    return None;
                }
                Extent::default()
            }
            Self::Chroma8 | Self::Chroma16 => {
                let sample_bytes = if matches!(self, Self::Chroma16) { 4 } else { 2 };
                let extent = Extent {
                    width: second.width,
                    height: second.height,
                };
                if !first.contains(extent) || second.pitch < second.width.wrapping_mul(sample_bytes)
                {
                    return None;
                }
                // Match NSUInteger arithmetic, rounding a partial sample up.
                let scale = |pixels: usize, samples: usize, full: usize| {
                    pixels.wrapping_mul(samples).wrapping_add(full - 1) / full
                };
                Extent {
                    width: scale(crop.width, second.width, first.width),
                    height: scale(crop.height, second.height, first.height),
                }
            }
        };
        Some((second.pitch.wrapping_mul(second.height), chroma))
    }
}
