//! Pixel formats shared by the compute and render compilers.
//! The key is one-based and its order is part of the cached shader variant.
#![forbid(unsafe_code)]

mod read;
mod write;

use core::mem::offset_of;

// Native identifiers from graphics/v3d/mfv3d.h. The parity test checks the
// render and sampling translations against the actual C enum.
#[repr(u8)]
#[derive(Clone, Copy)]
pub(crate) enum Native {
    Bgra8Unorm = 0,
    Rgba8Unorm = 1,
    R32Uint = 2,
    Rgba16F = 3,
    R8Uint = 4,
    D32F = 5,
    D24S8 = 6,
    D16 = 7,
    Rg16F = 8,
    R16F = 9,
    Rgba32F = 10,
    Rg32F = 11,
    R32F = 12,
    R8Unorm = 13,
    Rg8Unorm = 14,
    Rgb10A2Unorm = 15,
    Rgba8Srgb = 16,
    Bgra8Srgb = 17,
    Rg16Uint = 18,
    Bgr10Xr = 19,
    Bgr10A2Unorm = 20,
    S8 = 21,
    Rg11B10F = 22,
    Rgb565 = 23,
    Rgba4 = 24,
    Rgb5A1 = 25,
    Bgr5A1 = 26,
    R8Sint = 27,
    Rg8Uint = 28,
    Rg8Sint = 29,
    Rgba8Uint = 30,
    Rgba8Sint = 31,
    R16Uint = 32,
    R16Sint = 33,
    Rg16Sint = 34,
    Rgba16Uint = 35,
    Rgba16Sint = 36,
    R32Sint = 37,
    Rg32Uint = 38,
    Rg32Sint = 39,
    Rgba32Uint = 40,
    Rgba32Sint = 41,
    Rgb10A2Uint = 42,
    R16Unorm = 43,
    Rg16Unorm = 44,
    Rgba16Unorm = 45,
    R16Snorm = 46,
    Rg16Snorm = 47,
    Rgba16Snorm = 48,
    R8Snorm = 49,
    Rg8Snorm = 50,
    Rgba8Snorm = 51,
    Bc1 = 52,
    Rgb9E5 = 58,
    Etc2Rgb8 = 59,
    Astc4X4 = 69,
    Astc4X4Srgb = 83,
}

// NIR lowering still switches on enum fmt_id in mfcs_texture.h.
#[repr(u8)]
#[derive(Clone, Copy)]
enum Kind {
    Rgba8 = 1,
    Bgra8,
    R8,
    A8,
    Rg8,
    Rgba16F,
    Rg16F,
    R16F,
    Rgba32F,
    Rg32F,
    R32F,
    Rgba16Un,
    Rg16Un,
    R16Un,
    Rgb10A2,
    Gbgr422,
    Bgrg422,
    X420,
    R32Ui,
    D32F,
    D16,
    Rg16Ui,
    Rgb10A2Ui,
    S8,
    Int,
    Astc,
    Etc,
    Rg11B10F,
    Rgb9E5,
    Snorm,
    Packed16,
    Bc,
}

use Kind::*;

pub const UNSUPPORTED: u8 = u8::MAX;
const RGBA: [u8; 4] = [2, 3, 4, 5];
const RGB: [u8; 4] = [2, 3, 4, 1];
const RG: [u8; 4] = [2, 3, 0, 1];
const R: [u8; 4] = [2, 0, 0, 1];

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Format {
    pub(crate) metal: u32,
    kind: Kind,
    bytes: u8,
    srgb: u8,
    alpha: u8,
    channels: u8,
    bits: u8,
    signed: u8,
    pub key: u8,
    pub tmu: u8,
    pub wide: u8,
    pub alignment: u8,
    integer: u8,
    subsampled: u8,
    tmu_only: u8,
    pub(crate) inexact: u8,
    pub(super) swizzle: [u8; 4],
    packed: [[u8; 2]; 4],
}

pub const fn target(metal: u32) -> Option<u8> {
    Some(match metal {
        70 => Native::Rgba8Unorm as u8,
        71 => Native::Rgba8Srgb as u8,
        80 => Native::Bgra8Unorm as u8,
        81 => Native::Bgra8Srgb as u8,
        115 => Native::Rgba16F as u8,
        554 => Native::Bgr10Xr as u8,
        63 => Native::Rg16Uint as u8,
        65 => Native::Rg16F as u8,
        25 => Native::R16F as u8,
        125 => Native::Rgba32F as u8,
        105 => Native::Rg32F as u8,
        55 => Native::R32F as u8,
        10 => Native::R8Unorm as u8,
        30 => Native::Rg8Unorm as u8,
        90 => Native::Rgb10A2Unorm as u8,
        94 => Native::Bgr10A2Unorm as u8,
        92 => Native::Rg11B10F as u8,
        93 => Native::Rgb9E5 as u8,
        40 => Native::Rgb565 as u8,
        41 => Native::Rgb5A1 as u8,
        42 => Native::Rgba4 as u8,
        43 => Native::Bgr5A1 as u8,
        53 => Native::R32Uint as u8,
        13 => Native::R8Uint as u8,
        14 => Native::R8Sint as u8,
        23 => Native::R16Uint as u8,
        24 => Native::R16Sint as u8,
        33 => Native::Rg8Uint as u8,
        34 => Native::Rg8Sint as u8,
        54 => Native::R32Sint as u8,
        64 => Native::Rg16Sint as u8,
        73 => Native::Rgba8Uint as u8,
        74 => Native::Rgba8Sint as u8,
        91 => Native::Rgb10A2Uint as u8,
        103 => Native::Rg32Uint as u8,
        104 => Native::Rg32Sint as u8,
        113 => Native::Rgba16Uint as u8,
        114 => Native::Rgba16Sint as u8,
        123 => Native::Rgba32Uint as u8,
        124 => Native::Rgba32Sint as u8,
        20 => Native::R16Unorm as u8,
        60 => Native::Rg16Unorm as u8,
        110 => Native::Rgba16Unorm as u8,
        12 => Native::R8Snorm as u8,
        32 => Native::Rg8Snorm as u8,
        72 => Native::Rgba8Snorm as u8,
        22 => Native::R16Snorm as u8,
        62 => Native::Rg16Snorm as u8,
        112 => Native::Rgba16Snorm as u8,
        _ => return None,
    })
}

const fn format(metal: u32, kind: Kind, bytes: u8, alpha: bool) -> Format {
    let subsampled = matches!(kind, Gbgr422 | Bgrg422 | X420);
    Format {
        metal,
        kind,
        bytes,
        srgb: 0,
        alpha: alpha as u8,
        channels: 0,
        bits: 0,
        signed: 0,
        key: 0,
        tmu: UNSUPPORTED,
        wide: matches!(kind, Rgba32F | Rg32F | R32F) as u8,
        alignment: if bytes > 4 {
            8
        } else if subsampled {
            4
        } else {
            bytes
        },
        integer: matches!(kind, Int | Rg16Ui | R32Ui | Rgb10A2Ui | S8) as u8,
        subsampled: subsampled as u8,
        tmu_only: matches!(kind, Astc | Etc) as u8,
        // Hardware filtering rounds to fp16 even when the shader result is fp32.
        inexact: matches!(kind, Rgb10A2 | Rgba16F | Rg16F | R16F | Rg11B10F) as u8,
        swizzle: RGBA,
        packed: match metal {
            40 => [[11, 5], [5, 6], [0, 5], [0, 0]],
            41 => [[11, 5], [6, 5], [1, 5], [0, 1]],
            42 => [[12, 4], [8, 4], [4, 4], [0, 4]],
            43 => [[10, 5], [5, 5], [0, 5], [15, 1]],
            _ => [[0; 2]; 4],
        },
    }
}

impl Format {
    pub(super) fn bytes(&self) -> u32 {
        self.bytes.into()
    }

    /// Number of whole words that can be copied without a conversion.
    pub(super) fn imageblock_words(&self, channels: u32, bits: u32) -> Option<u32> {
        match (self.kind, channels, bits) {
            (Rg16F, 2, 16) => Some(1),
            (Rgba16F, 4, 16) => Some(2),
            (Rgba32F, 4, 32) => Some(4),
            _ => None,
        }
    }

    pub(super) fn block_compressed(&self) -> bool {
        matches!(self.kind, Bc)
    }

    pub(super) fn is_integer(&self) -> bool {
        self.integer != 0
    }

    pub(crate) fn is_rgba16f(&self) -> bool {
        matches!(self.kind, Rgba16F)
    }

    pub(crate) fn tmu_only(&self) -> bool {
        self.tmu_only != 0
    }

    pub(crate) fn is_subsampled(&self) -> bool {
        self.subsampled != 0
    }

    pub(super) fn has_alpha(&self) -> bool {
        self.alpha != 0
    }

    pub(super) fn average_cube_corners(&self) -> bool {
        matches!(self.kind, Rgba8 | Bgra8 | R8 | Rg8 | A8)
    }

    const fn srgb(mut self) -> Self {
        self.srgb = 1;
        self
    }

    const fn channels(mut self, count: u8, bits: u8, signed: bool) -> Self {
        self.channels = count;
        self.bits = bits;
        self.signed = signed as u8;
        self
    }

    // V3D selects 0/1 for constants, 2..5 for RGBA. For ordinary colour
    // formats the texture and tile-buffer format identifiers are identical.
    const fn sampling(&self) -> (u8, [u8; 4]) {
        let swizzle = match self.kind {
            A8 => return (Native::R8Unorm as u8, [0, 0, 0, 2]),
            Astc => {
                // Metal skips one block size after 6x6 in both ASTC ranges.
                let (base, first) = if self.srgb != 0 {
                    (Native::Astc4X4Srgb, 186)
                } else {
                    (Native::Astc4X4, 204)
                };
                let index = (self.metal - first) as u8;
                return (base as u8 + index - (index > 5) as u8, RGBA);
            }
            Etc => {
                let swizzle = match self.channels {
                    0..=1 => RGB,
                    2..=5 => RGBA,
                    6..=7 => R,
                    _ => RG,
                };
                return (Native::Etc2Rgb8 as u8 + self.channels, swizzle);
            }
            Bc if self.channels <= 3 => {
                return (
                    Native::Bc1 as u8 + (self.channels - 1) * 2 + self.srgb,
                    RGBA,
                );
            }
            R8 | R16F | R32F => R,
            Rg8 | Rg16F | Rg32F => RG,
            Rg11B10F | Rgb9E5 => RGB,
            Packed16 if self.metal == 40 => RGB,
            Snorm if self.bits == 8 => match self.channels {
                1 => R,
                2 => RG,
                _ => RGBA,
            },
            Rgba8 | Bgra8 | Rgba16F | Rgba32F | Rgb10A2 | Packed16 => RGBA,
            _ => return (UNSUPPORTED, RGBA),
        };
        // Single- and two-channel sRGB have no native mapping.
        match target(self.metal) {
            Some(native) => (native, swizzle),
            None => (UNSUPPORTED, RGBA),
        }
    }
}

const fn catalog<const N: usize>(mut formats: [Format; N]) -> [Format; N] {
    assert!(N <= u8::MAX as usize);
    let mut i = 0;
    while i < N {
        formats[i].key = (i + 1) as u8;
        (formats[i].tmu, formats[i].swizzle) = formats[i].sampling();
        i += 1;
    }
    formats
}

// Append formats here. Existing entries must keep their one-based index.
static FORMATS: &[Format] = &catalog([
    format(1, A8, 1, true),
    format(10, R8, 1, false),
    format(11, R8, 1, false).srgb(),
    format(20, R16Un, 2, false),
    format(25, R16F, 2, false),
    format(30, Rg8, 2, false),
    format(31, Rg8, 2, false).srgb(),
    format(55, R32F, 4, false),
    format(60, Rg16Un, 4, false),
    format(63, Rg16Ui, 4, false),
    format(194, Astc, 16, true).srgb(),
    format(212, Astc, 16, true),
    format(65, Rg16F, 4, false),
    format(70, Rgba8, 4, true),
    format(71, Rgba8, 4, true).srgb(),
    format(80, Bgra8, 4, true),
    format(81, Bgra8, 4, true).srgb(),
    format(90, Rgb10A2, 4, true),
    format(105, Rg32F, 8, false),
    format(110, Rgba16Un, 8, true),
    format(115, Rgba16F, 8, true),
    format(125, Rgba32F, 16, true),
    format(240, Gbgr422, 2, false),
    format(241, Bgrg422, 2, false),
    format(53, R32Ui, 4, false),
    format(252, D32F, 4, false),
    format(250, D16, 2, false),
    format(13, Int, 1, false).channels(1, 8, false),
    format(14, Int, 1, false).channels(1, 8, true),
    format(23, Int, 2, false).channels(1, 16, false),
    format(24, Int, 2, false).channels(1, 16, true),
    format(33, Int, 2, false).channels(2, 8, false),
    format(34, Int, 2, false).channels(2, 8, true),
    format(54, Int, 4, false).channels(1, 32, true),
    format(64, Int, 4, false).channels(2, 16, true),
    format(73, Int, 4, true).channels(4, 8, false),
    format(74, Int, 4, true).channels(4, 8, true),
    format(103, Int, 8, false).channels(2, 32, false),
    format(104, Int, 8, false).channels(2, 32, true),
    format(113, Int, 8, true).channels(4, 16, false),
    format(114, Int, 8, true).channels(4, 16, true),
    format(123, Int, 16, true).channels(4, 32, false),
    format(124, Int, 16, true).channels(4, 32, true),
    format(94, Rgb10A2, 4, true),
    format(92, Rg11B10F, 4, false),
    format(186, Astc, 16, true).srgb(),
    format(187, Astc, 16, true).srgb(),
    format(188, Astc, 16, true).srgb(),
    format(189, Astc, 16, true).srgb(),
    format(190, Astc, 16, true).srgb(),
    format(192, Astc, 16, true).srgb(),
    format(193, Astc, 16, true).srgb(),
    format(195, Astc, 16, true).srgb(),
    format(196, Astc, 16, true).srgb(),
    format(197, Astc, 16, true).srgb(),
    format(198, Astc, 16, true).srgb(),
    format(199, Astc, 16, true).srgb(),
    format(200, Astc, 16, true).srgb(),
    format(204, Astc, 16, true),
    format(205, Astc, 16, true),
    format(206, Astc, 16, true),
    format(207, Astc, 16, true),
    format(208, Astc, 16, true),
    format(210, Astc, 16, true),
    format(211, Astc, 16, true),
    format(213, Astc, 16, true),
    format(214, Astc, 16, true),
    format(215, Astc, 16, true),
    format(216, Astc, 16, true),
    format(217, Astc, 16, true),
    format(218, Astc, 16, true),
    format(12, Snorm, 1, false).channels(1, 8, false),
    format(32, Snorm, 2, false).channels(2, 8, false),
    format(72, Snorm, 4, true).channels(4, 8, false),
    format(22, Snorm, 2, false).channels(1, 16, false),
    format(62, Snorm, 4, false).channels(2, 16, false),
    format(112, Snorm, 8, true).channels(4, 16, false),
    format(93, Rgb9E5, 4, false),
    format(40, Packed16, 2, false),
    format(41, Packed16, 2, true),
    format(42, Packed16, 2, true),
    format(43, Packed16, 2, true),
    format(130, Bc, 8, true).channels(1, 0, false),
    format(131, Bc, 8, true).srgb().channels(1, 0, false),
    format(132, Bc, 16, true).channels(2, 0, false),
    format(133, Bc, 16, true).srgb().channels(2, 0, false),
    format(134, Bc, 16, true).channels(3, 0, false),
    format(135, Bc, 16, true).srgb().channels(3, 0, false),
    format(140, Bc, 8, false).channels(4, 0, false),
    format(141, Bc, 8, false).channels(4, 0, true),
    format(142, Bc, 16, false).channels(5, 0, false),
    format(143, Bc, 16, false).channels(5, 0, true),
    format(91, Rgb10A2Ui, 4, true),
    format(253, S8, 1, false),
    format(170, Etc, 8, false).channels(6, 0, false),
    format(172, Etc, 8, false).channels(7, 0, false),
    format(174, Etc, 16, false).channels(8, 0, false),
    format(176, Etc, 16, false).channels(9, 0, false),
    format(178, Etc, 16, true).channels(4, 0, false),
    format(179, Etc, 16, true).srgb().channels(5, 0, false),
    format(180, Etc, 8, false),
    format(181, Etc, 8, false).srgb().channels(1, 0, false),
    format(182, Etc, 8, true).channels(2, 0, false),
    format(183, Etc, 8, true).srgb().channels(3, 0, false),
    format(543, X420, 2, false),
]);

pub fn lookup(metal: u32) -> Option<&'static Format> {
    FORMATS.iter().find(|format| format.metal == metal)
}

// BC and ETC rows always cover four texels, including BC formats read
// through memory. Only ASTC needs the geometry of the native TMU format.
pub(crate) fn block_height(metal: u32) -> u32 {
    let Some(format) = lookup(metal) else {
        return 1;
    };
    match format.kind {
        Bc | Etc => 4,
        Astc => pectin_graphics_layout::image::block(format.tmu.into())
            .height
            .into(),
        _ => 1,
    }
}

pub fn from_key(key: u8) -> Option<&'static Format> {
    FORMATS.get(usize::from(key.checked_sub(1)?))
}

const _: () = {
    assert!(size_of::<Format>() == 32 && align_of::<Format>() == 4);
    assert!(offset_of!(Format, metal) == 0 && offset_of!(Format, kind) == 4);
    assert!(offset_of!(Format, bytes) == 5 && offset_of!(Format, srgb) == 6);
    assert!(offset_of!(Format, alpha) == 7 && offset_of!(Format, channels) == 8);
    assert!(offset_of!(Format, bits) == 9 && offset_of!(Format, signed) == 10);
    assert!(offset_of!(Format, key) == 11 && offset_of!(Format, tmu) == 12);
    assert!(offset_of!(Format, wide) == 13 && offset_of!(Format, alignment) == 14);
    assert!(offset_of!(Format, integer) == 15 && offset_of!(Format, subsampled) == 16);
    assert!(offset_of!(Format, tmu_only) == 17 && offset_of!(Format, inexact) == 18);
    assert!(offset_of!(Format, swizzle) == 19 && offset_of!(Format, packed) == 23);
};
