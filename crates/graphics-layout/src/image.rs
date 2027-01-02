//! V3D 7.1 image layout, translated from mfv3d_job.c.
//!
//! Adapted from Mesa 26.3.2 src/broadcom/vulkan/{v3dv_image.c, v3dv_limits.h,
//! v3dvx_formats.c, v3dvx_meta_common.c} and src/broadcom/common/v3d_tiling.c.
//! Copyright © 2014-2017 Broadcom, © 2019-2021 Raspberry Pi Ltd.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

#![forbid(unsafe_code)]

use crate::{LAST_UNPADDED_ROW, PAGE_BYTES, align, blocks, padding};
use core::mem::offset_of;

/// Expand a binary16 texel or sampler field exactly, including signed
/// zeros, subnormals and NaN payloads. Shared by the graphics comparisons.
pub fn decode_half(bits: u16) -> f32 {
    let sign = u32::from(bits & 0x8000) << 16;
    let exponent = u32::from(bits >> 10) & 31;
    let fraction = bits & 1023;
    let magnitude = match exponent {
        0 => (f32::from(fraction) / 16_777_216.0).to_bits(),
        31 => 0x7f80_0000 | (u32::from(fraction) << 13),
        _ => ((exponent + 112) << 23) | (u32::from(fraction) << 13),
    };
    f32::from_bits(sign | magnitude)
}

// mfv3d.h accepts arithmetic on format identifiers (including the intermediate
// ASTC sizes). Preserve the native default case for unrecognized values.
pub mod format {
    pub const BGRA8_UNORM: u32 = 0;
    pub const RGBA8_UNORM: u32 = 1;
    pub const R32_UINT: u32 = 2;
    pub const RGBA16F: u32 = 3;
    pub const R8_UINT: u32 = 4;
    pub const D32F: u32 = 5;
    pub const D24S8: u32 = 6;
    pub const D16: u32 = 7;
    pub const RG16F: u32 = 8;
    pub const R16F: u32 = 9;
    pub const RGBA32F: u32 = 10;
    pub const RG32F: u32 = 11;
    pub const R32F: u32 = 12;
    pub const R8_UNORM: u32 = 13;
    pub const RG8_UNORM: u32 = 14;
    pub const RGB10A2_UNORM: u32 = 15;
    pub const RGBA8_SRGB: u32 = 16;
    pub const BGRA8_SRGB: u32 = 17;
    pub const RG16_UINT: u32 = 18;
    pub const BGR10_XR: u32 = 19;
    pub const BGR10A2_UNORM: u32 = 20;
    pub const S8: u32 = 21;
    pub const RG11B10F: u32 = 22;
    pub const RGB565: u32 = 23;
    pub const RGBA4: u32 = 24;
    pub const RGB5A1: u32 = 25;
    pub const BGR5A1: u32 = 26;
    pub const R8_SINT: u32 = 27;
    pub const RG8_UINT: u32 = 28;
    pub const RG8_SINT: u32 = 29;
    pub const RGBA8_UINT: u32 = 30;
    pub const RGBA8_SINT: u32 = 31;
    pub const R16_UINT: u32 = 32;
    pub const R16_SINT: u32 = 33;
    pub const RG16_SINT: u32 = 34;
    pub const RGBA16_UINT: u32 = 35;
    pub const RGBA16_SINT: u32 = 36;
    pub const R32_SINT: u32 = 37;
    pub const RG32_UINT: u32 = 38;
    pub const RG32_SINT: u32 = 39;
    pub const RGBA32_UINT: u32 = 40;
    pub const RGBA32_SINT: u32 = 41;
    pub const RGB10A2_UINT: u32 = 42;
    pub const R16_UNORM: u32 = 43;
    pub const RG16_UNORM: u32 = 44;
    pub const RGBA16_UNORM: u32 = 45;
    pub const R16_SNORM: u32 = 46;
    pub const RG16_SNORM: u32 = 47;
    pub const RGBA16_SNORM: u32 = 48;
    pub const R8_SNORM: u32 = 49;
    pub const RG8_SNORM: u32 = 50;
    pub const RGBA8_SNORM: u32 = 51;
    pub const BC1: u32 = 52;
    pub const BC1_SRGB: u32 = 53;
    pub const BC2: u32 = 54;
    pub const BC2_SRGB: u32 = 55;
    pub const BC3: u32 = 56;
    pub const BC3_SRGB: u32 = 57;
    pub const RGB9E5: u32 = 58;
    pub const ETC2_RGB8: u32 = 59;
    pub const ETC2_RGB8_SRGB: u32 = 60;
    pub const ETC2_RGB8A1: u32 = 61;
    pub const ETC2_RGB8A1_SRGB: u32 = 62;
    pub const ETC2_RGBA8: u32 = 63;
    pub const ETC2_RGBA8_SRGB: u32 = 64;
    pub const EAC_R11: u32 = 65;
    pub const EAC_R11_SNORM: u32 = 66;
    pub const EAC_RG11: u32 = 67;
    pub const EAC_RG11_SNORM: u32 = 68;
    pub const ASTC_4X4: u32 = 69;
    pub const ASTC_12X12: u32 = 82;
    pub const ASTC_4X4_SRGB: u32 = 83;
    pub const ASTC_12X12_SRGB: u32 = 96;
}

use format::*;

pub const RASTER: u32 = 0;
pub const UIF_NO_XOR: u32 = 1;
pub const UIF_XOR: u32 = 2;
pub const LINEARTILE: u32 = 3;
pub const UBLINEAR_1: u32 = 4;
pub const UBLINEAR_2: u32 = 5;
pub const MAX_LEVELS: usize = 15;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Block {
    pub width: u8,
    pub height: u8,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Level {
    pub offset: u32,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub padded_height: u32,
    pub tiling: u32,
}

#[repr(C)]
#[derive(Clone, Default)]
pub struct Miptree {
    pub levels: u32,
    pub size: u32,
    pub slice: [Level; MAX_LEVELS],
}

const _: () = {
    assert!(size_of::<Block>() == 2 && align_of::<Block>() == 1);
    assert!(offset_of!(Level, width) == 4 && offset_of!(Level, height) == 8);
    assert!(size_of::<Level>() == 24 && offset_of!(Level, tiling) == 20);
    assert!(size_of::<Miptree>() == 368 && align_of::<Miptree>() == 4);
    assert!(offset_of!(Miptree, levels) == 0 && offset_of!(Miptree, size) == 4);
    assert!(offset_of!(Miptree, slice) == 8);
};

/// Translate MTLPixelFormat to the V3D target identifier shared by pass setup,
/// shader keys and tile-buffer resolve selection. Moved from the compiler's
/// texture/format.rs at 3b4a9627. The parity fixture checks the native enum.
pub const fn metal_target(metal: u32) -> Option<u8> {
    Some(match metal {
        70 => RGBA8_UNORM,
        71 => RGBA8_SRGB,
        80 => BGRA8_UNORM,
        81 => BGRA8_SRGB,
        115 => RGBA16F,
        554 => BGR10_XR,
        63 => RG16_UINT,
        65 => RG16F,
        25 => R16F,
        125 => RGBA32F,
        105 => RG32F,
        55 => R32F,
        10 => R8_UNORM,
        30 => RG8_UNORM,
        90 => RGB10A2_UNORM,
        94 => BGR10A2_UNORM,
        92 => RG11B10F,
        93 => RGB9E5,
        40 => RGB565,
        41 => RGB5A1,
        42 => RGBA4,
        43 => BGR5A1,
        53 => R32_UINT,
        13 => R8_UINT,
        14 => R8_SINT,
        23 => R16_UINT,
        24 => R16_SINT,
        33 => RG8_UINT,
        34 => RG8_SINT,
        54 => R32_SINT,
        64 => RG16_SINT,
        73 => RGBA8_UINT,
        74 => RGBA8_SINT,
        91 => RGB10A2_UINT,
        103 => RG32_UINT,
        104 => RG32_SINT,
        113 => RGBA16_UINT,
        114 => RGBA16_SINT,
        123 => RGBA32_UINT,
        124 => RGBA32_SINT,
        20 => R16_UNORM,
        60 => RG16_UNORM,
        110 => RGBA16_UNORM,
        12 => R8_SNORM,
        32 => RG8_SNORM,
        72 => RGBA8_SNORM,
        22 => R16_SNORM,
        62 => RG16_SNORM,
        112 => RGBA16_SNORM,
        _ => return None,
    } as u8)
}

/// A render target can use hardware resolves exactly when the tile buffer
/// can blend it. Unknown Metal formats require a shader resolve.
pub fn metal_resolves(metal: u32) -> bool {
    metal_target(metal).is_some_and(|fmt| blends(u32::from(fmt)))
}

// The V3D tile buffer blends and resolves 8-bit normalized and half-float
// targets. Integer targets include formats converted in the fragment shader.
pub fn blends(fmt: u32) -> bool {
    !matches!(
        fmt,
        R32_UINT | R8_UINT | RG16_UINT | BGR10_XR | RGB9E5 | R8_SINT
            ..=RGBA8_SNORM | RGBA32F | RG32F | R32F
    )
}

pub fn cpp(fmt: u32) -> u32 {
    match fmt {
        S8 | R8_UNORM | R8_UINT | R8_SINT | R8_SNORM => 1,
        D16 | R16F | RGB565 | RGBA4 | RGB5A1 | BGR5A1 | RG8_UNORM | RG8_UINT | RG8_SINT
        | R16_UINT | R16_SINT | R16_UNORM | R16_SNORM | RG8_SNORM => 2,
        BGRA8_UNORM | RGBA8_UNORM | R32_UINT | D32F | D24S8 | RG16F | R32F | RGB10A2_UNORM
        | RGBA8_SRGB | BGRA8_SRGB | RG16_UINT | BGR10_XR | BGR10A2_UNORM | RG11B10F
        | RGBA8_UINT | RGBA8_SINT | RG16_SINT | R32_SINT | RGB10A2_UINT | RG16_UNORM
        | RG16_SNORM | RGBA8_SNORM | RGB9E5 => 4,
        BC1 | BC1_SRGB | RGBA16F | RG32F | RGBA16_UINT | RGBA16_SINT | RG32_UINT | RG32_SINT
        | RGBA16_UNORM | RGBA16_SNORM | ETC2_RGB8 | ETC2_RGB8_SRGB | ETC2_RGB8A1
        | ETC2_RGB8A1_SRGB | EAC_R11 | EAC_R11_SNORM => 8,
        BC2
        | BC2_SRGB
        | BC3
        | BC3_SRGB
        | RGBA32F
        | RGBA32_UINT
        | RGBA32_SINT
        | ETC2_RGBA8
        | ETC2_RGBA8_SRGB
        | EAC_RG11
        | EAC_RG11_SNORM
        | ASTC_4X4..=ASTC_12X12
        | ASTC_4X4_SRGB..=ASTC_12X12_SRGB => 16,
        _ => 4,
    }
}

pub fn block(fmt: u32) -> Block {
    const ASTC: [(u8, u8); 14] = [
        (4, 4),
        (5, 4),
        (5, 5),
        (6, 5),
        (6, 6),
        (8, 5),
        (8, 6),
        (8, 8),
        (10, 5),
        (10, 6),
        (10, 8),
        (10, 10),
        (12, 10),
        (12, 12),
    ];
    let (width, height) = match fmt {
        BC1..=BC3_SRGB | ETC2_RGB8..=EAC_RG11_SNORM => (4, 4),
        ASTC_4X4..=ASTC_12X12_SRGB => ASTC[(fmt - ASTC_4X4) as usize % ASTC.len()],
        _ => (1, 1),
    };
    Block { width, height }
}

struct Geometry {
    cpp: u32,
    block_w: u32,
    block_h: u32,
    utile_w: u32,
    utile_h: u32,
}

impl Geometry {
    fn new(fmt: u32) -> Self {
        let cpp = cpp(fmt);
        let (utile_w, utile_h) = crate::utile(cpp);
        let tile = block(fmt);
        Self {
            cpp,
            block_w: tile.width.into(),
            block_h: tile.height.into(),
            utile_w,
            utile_h,
        }
    }

    // The TFU and memory layout address whole blocks. The TMU still sees
    // the logical width and height, even for a partial last block.
    fn layout(&self, width: u32, height: u32, mip: bool) -> Level {
        let w = blocks(width, self.block_w);
        let h = blocks(height, self.block_h);
        let uw = self.utile_w * 2;
        let uh = self.utile_h * 2;
        let (tiling, pitch, padded_height) = if mip && (w <= self.utile_w || h <= self.utile_h) {
            (LINEARTILE, align(w, self.utile_w), align(h, self.utile_h))
        } else if mip && w <= uw {
            (UBLINEAR_1, align(w, uw), align(h, uh))
        } else if mip && w <= 2 * uw {
            (UBLINEAR_2, align(w, 2 * uw), align(h, uh))
        } else {
            let (pitch, height, xor) = crate::uif(w, h, self.utile_w, self.utile_h);
            (if xor { UIF_XOR } else { UIF_NO_XOR }, pitch, height)
        };
        Level {
            width,
            height,
            stride: pitch.wrapping_mul(self.cpp),
            padded_height,
            tiling,
            offset: 0,
        }
    }
}

impl Level {
    fn size(&self) -> u32 {
        self.stride.wrapping_mul(self.padded_height)
    }

    pub fn padded_height_ub(&self, format: u32) -> u32 {
        match self.tiling {
            UIF_NO_XOR | UIF_XOR => self.padded_height / (2 * Geometry::new(format).utile_h),
            _ => 0,
        }
    }
}

pub fn uif_level(width: u32, height: u32, format: u32) -> Level {
    Geometry::new(format).layout(width, height, false)
}

pub fn uif_size(width: u32, height: u32, format: u32) -> u32 {
    uif_level(width, height, format).size()
}

/// Four samples occupy a 2×2 square. The stencil shader reads the
/// padded UIF block rows and bit 31 selects XOR addressing.
pub fn stencil_layout(width: u32, height: u32, msaa: bool) -> u32 {
    let scale = if msaa { 2 } else { 1 };
    let level = uif_level(width.wrapping_mul(scale), height.wrapping_mul(scale), S8);
    level.padded_height_ub(S8) | (u32::from(level.tiling == UIF_XOR) << 31)
}

pub fn uif_pad(height: u32, fmt: u32) -> u32 {
    let geometry = Geometry::new(fmt);
    padding(blocks(
        blocks(height, geometry.block_h),
        2 * geometry.utile_h,
    ))
}

fn minify(size: u32, level: usize) -> u32 {
    (size >> level).max(1)
}

// Round level 1 up to a power of two in blocks, then minify in texels.
fn padded_extent(size: u32, block: u32) -> u32 {
    blocks(minify(size, 1), block)
        .next_power_of_two()
        .wrapping_mul(2 * block)
}

impl Miptree {
    pub fn layout(width: u32, height: u32, fmt: u32, levels: u32) -> Option<Self> {
        if width == 0 || height == 0 || levels == 0 || levels as usize > MAX_LEVELS {
            return None;
        }
        let mut tree = Self {
            levels,
            ..Self::default()
        };
        let geometry = Geometry::new(fmt);
        let pot_width = padded_extent(width, geometry.block_w);
        let pot_height = padded_extent(height, geometry.block_h);
        let mut offset = 0u32;
        let slices = &mut tree.slice[..levels as usize];
        // The smallest level comes first. Page-align level 0 by shifting the whole chain.
        for (index, level) in slices.iter_mut().enumerate().rev() {
            let w = if index < 2 { width } else { pot_width };
            let h = if index < 2 { height } else { pot_height };
            *level = geometry.layout(minify(w, index), minify(h, index), true);
            level.width = minify(width, index);
            level.height = minify(height, index);
            level.offset = offset;
            let mut size = level.size();
            // Level 1 must be page-aligned when it or a smaller level could use UIF XOR.
            if index == 1
                && level.stride / geometry.cpp > 8 * geometry.utile_w
                && level.padded_height > LAST_UNPADDED_ROW * 2 * geometry.utile_h
            {
                size = align(size, PAGE_BYTES);
            }
            offset = offset.wrapping_add(size);
        }
        let first = slices[0].offset;
        let shift = align(first, PAGE_BYTES).wrapping_sub(first);
        for level in slices {
            level.offset = level.offset.wrapping_add(shift);
        }
        tree.size = offset.wrapping_add(shift);
        Some(tree)
    }
}
