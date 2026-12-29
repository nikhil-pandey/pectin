//! V3D 7.1 image layout and texture transfers, translated from mfv3d_job.c.
//!
//! Adapted from Mesa 26.3.2 src/broadcom/vulkan/{v3dv_image.c, v3dv_limits.h,
//! v3dvx_formats.c, v3dvx_meta_common.c} and src/broadcom/common/v3d_tiling.c.
//! Copyright © 2014-2017 Broadcom, © 2019-2021 Raspberry Pi Ltd.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

#![forbid(unsafe_code)]

use crate::abi::{Buffer, SubmitTfu};
use core::mem::{align_of, offset_of, size_of};

// mfv3d.h accepts arithmetic on format identifiers (including the intermediate
// ASTC sizes). Preserve the native default case for unrecognized values.
pub(crate) mod format {
    pub const BGRA8_UNORM: u32 = 0;
    pub(crate) const RGBA8_UNORM: u32 = 1;
    pub(crate) const R32_UINT: u32 = 2;
    pub(crate) const RGBA16F: u32 = 3;
    pub(crate) const R8_UINT: u32 = 4;
    pub const D32F: u32 = 5;
    pub const D24S8: u32 = 6;
    pub(crate) const D16: u32 = 7;
    pub(crate) const RG16F: u32 = 8;
    pub(crate) const R16F: u32 = 9;
    pub(crate) const RGBA32F: u32 = 10;
    pub(crate) const RG32F: u32 = 11;
    pub(crate) const R32F: u32 = 12;
    pub(crate) const R8_UNORM: u32 = 13;
    pub(crate) const RG8_UNORM: u32 = 14;
    pub(crate) const RGB10A2_UNORM: u32 = 15;
    pub(crate) const RGBA8_SRGB: u32 = 16;
    pub(crate) const BGRA8_SRGB: u32 = 17;
    pub(crate) const RG16_UINT: u32 = 18;
    pub(crate) const BGR10_XR: u32 = 19;
    pub(crate) const BGR10A2_UNORM: u32 = 20;
    pub(crate) const S8: u32 = 21;
    pub(crate) const RG11B10F: u32 = 22;
    pub(crate) const RGB565: u32 = 23;
    pub(crate) const RGBA4: u32 = 24;
    pub(crate) const RGB5A1: u32 = 25;
    pub(crate) const BGR5A1: u32 = 26;
    pub(crate) const R8_SINT: u32 = 27;
    pub(crate) const RG8_UINT: u32 = 28;
    pub(crate) const RG8_SINT: u32 = 29;
    pub(crate) const RGBA8_UINT: u32 = 30;
    pub(crate) const RGBA8_SINT: u32 = 31;
    pub(crate) const R16_UINT: u32 = 32;
    pub(crate) const R16_SINT: u32 = 33;
    pub(crate) const RG16_SINT: u32 = 34;
    pub(crate) const RGBA16_UINT: u32 = 35;
    pub(crate) const RGBA16_SINT: u32 = 36;
    pub(crate) const R32_SINT: u32 = 37;
    pub(crate) const RG32_UINT: u32 = 38;
    pub(crate) const RG32_SINT: u32 = 39;
    pub(crate) const RGBA32_UINT: u32 = 40;
    pub(crate) const RGBA32_SINT: u32 = 41;
    pub(crate) const RGB10A2_UINT: u32 = 42;
    pub(crate) const R16_UNORM: u32 = 43;
    pub(crate) const RG16_UNORM: u32 = 44;
    pub(crate) const RGBA16_UNORM: u32 = 45;
    pub(crate) const R16_SNORM: u32 = 46;
    pub(crate) const RG16_SNORM: u32 = 47;
    pub(crate) const RGBA16_SNORM: u32 = 48;
    pub(crate) const R8_SNORM: u32 = 49;
    pub(crate) const RG8_SNORM: u32 = 50;
    pub(crate) const RGBA8_SNORM: u32 = 51;
    pub(crate) const BC1: u32 = 52;
    pub(crate) const BC1_SRGB: u32 = 53;
    pub(crate) const BC2: u32 = 54;
    pub(crate) const BC2_SRGB: u32 = 55;
    pub(crate) const BC3: u32 = 56;
    pub(crate) const BC3_SRGB: u32 = 57;
    pub(crate) const RGB9E5: u32 = 58;
    pub(crate) const ETC2_RGB8: u32 = 59;
    pub(crate) const ETC2_RGB8_SRGB: u32 = 60;
    pub(crate) const ETC2_RGB8A1: u32 = 61;
    pub(crate) const ETC2_RGB8A1_SRGB: u32 = 62;
    pub(crate) const ETC2_RGBA8: u32 = 63;
    pub(crate) const ETC2_RGBA8_SRGB: u32 = 64;
    pub(crate) const EAC_R11: u32 = 65;
    pub(crate) const EAC_R11_SNORM: u32 = 66;
    pub(crate) const EAC_RG11: u32 = 67;
    pub(crate) const EAC_RG11_SNORM: u32 = 68;
    pub(crate) const ASTC_4X4: u32 = 69;
    pub(crate) const ASTC_12X12: u32 = 82;
    pub(crate) const ASTC_4X4_SRGB: u32 = 83;
    pub(crate) const ASTC_12X12_SRGB: u32 = 96;
}

use format::*;

pub const RASTER: u32 = 0;
const UIF_NO_XOR: u32 = 1;
pub const UIF_XOR: u32 = 2;
const LINEARTILE: u32 = 3;
const UBLINEAR_1: u32 = 4;
const UBLINEAR_2: u32 = 5;
const MAX_LEVELS: usize = 15;

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Block {
    width: u8,
    height: u8,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Surface {
    pub(crate) bo: *mut Buffer,
    pub offset: u32,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub padded_height_ub: u32,
    pub tiling: u32,
    pub format: u32,
    pub levels: u32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Level {
    offset: u32,
    width: u32,
    height: u32,
    stride: u32,
    padded_height: u32,
    tiling: u32,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Miptree {
    levels: u32,
    size: u32,
    slice: [Level; MAX_LEVELS],
}

const _: () = {
    assert!(size_of::<Block>() == 2 && align_of::<Block>() == 1);
    assert!(size_of::<Surface>() == 40 && align_of::<Surface>() == 8);
    assert!(offset_of!(Surface, bo) == 0);
    assert!(offset_of!(Surface, offset) == 8);
    assert!(offset_of!(Surface, width) == 12 && offset_of!(Surface, height) == 16);
    assert!(offset_of!(Surface, stride) == 20 && offset_of!(Surface, padded_height_ub) == 24);
    assert!(offset_of!(Surface, tiling) == 28);
    assert!(offset_of!(Surface, format) == 32);
    assert!(offset_of!(Surface, levels) == 36);
    assert!(size_of::<Level>() == 24 && offset_of!(Level, tiling) == 20);
    assert!(size_of::<Miptree>() == 368 && align_of::<Miptree>() == 4);
    assert!(offset_of!(Miptree, slice) == 8);
};

// The V3D tile buffer blends and resolves 8-bit normalized and half-float
// targets. Integer targets include formats converted in the fragment shader.
pub(crate) fn blends(fmt: u32) -> bool {
    !matches!(
        fmt,
        R32_UINT | R8_UINT | RG16_UINT | BGR10_XR | RGB9E5 | R8_SINT
            ..=RGBA8_SNORM | RGBA32F | RG32F | R32F
    )
}

pub(crate) fn cpp(fmt: u32) -> u32 {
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

pub(crate) fn block(fmt: u32) -> Block {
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

const PAGE_BYTES: u32 = 4096;
// A UIF row is four 256-byte blocks. The cache spans eight pages.
const CACHE_ROWS: u32 = 8 * PAGE_BYTES / 1024;
const ONE_AND_HALF_PAGES: u32 = 6;
const LAST_UNPADDED_ROW: u32 = CACHE_ROWS - ONE_AND_HALF_PAGES;

// Keep the native DIV_ROUND_UP_U and ALIGN_U unsigned arithmetic at the
// representable limits, including when callers query a size before allocation.
fn blocks(size: u32, unit: u32) -> u32 {
    size.wrapping_add(unit - 1) / unit
}

fn align(size: u32, unit: u32) -> u32 {
    blocks(size, unit) * unit
}

fn padding(rows: u32) -> u32 {
    let offset = rows % CACHE_ROWS;
    if offset == 0 {
        0
    } else if rows >= CACHE_ROWS && offset < ONE_AND_HALF_PAGES {
        ONE_AND_HALF_PAGES - offset
    } else if offset > LAST_UNPADDED_ROW {
        CACHE_ROWS - offset
    } else {
        0
    }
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
        // Mesa v3d_utile_width/height. Each microtile holds 64 bytes.
        let utile_w = match cpp {
            1 | 2 => 8,
            4 | 8 => 4,
            _ => 2,
        };
        let tile = block(fmt);
        Self {
            cpp,
            block_w: tile.width.into(),
            block_h: tile.height.into(),
            utile_w,
            utile_h: 64 / (utile_w * cpp),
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
            let rows = blocks(h, uh);
            let rows = rows + padding(rows);
            let tiling = if rows.is_multiple_of(CACHE_ROWS) {
                UIF_XOR
            } else {
                UIF_NO_XOR
            };
            (tiling, align(w, 4 * uw), rows.wrapping_mul(uh))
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

    fn surface(&self, bo: *mut Buffer, base: u32, format: u32, levels: u32) -> Surface {
        let padded_height_ub = match self.tiling {
            UIF_NO_XOR | UIF_XOR => self.padded_height / (2 * Geometry::new(format).utile_h),
            _ => 0,
        };
        Surface {
            bo,
            offset: base.wrapping_add(self.offset),
            width: self.width,
            height: self.height,
            stride: self.stride,
            padded_height_ub,
            tiling: self.tiling,
            format,
            levels,
        }
    }
}

pub(crate) fn raster_surface(
    bo: *mut Buffer,
    offset: u32,
    width: u32,
    height: u32,
    stride: u32,
    format: u32,
) -> Surface {
    Surface {
        bo,
        offset,
        width,
        height,
        stride,
        format,
        tiling: RASTER,
        ..Surface::default()
    }
}

pub(crate) fn uif_size(width: u32, height: u32, format: u32) -> u32 {
    Geometry::new(format).layout(width, height, false).size()
}

pub(crate) fn uif_surface(
    bo: *mut Buffer,
    offset: u32,
    width: u32,
    height: u32,
    fmt: u32,
) -> Surface {
    Geometry::new(fmt)
        .layout(width, height, false)
        .surface(bo, offset, fmt, 0)
}

// Four samples occupy a 2x2 square. The compiler's stencil_address
// reads the UIF block rows and uses bit 31 to select XOR addressing.
pub(crate) fn stencil_layout(width: u32, height: u32, msaa: bool) -> u32 {
    let scale = if msaa { 2 } else { 1 };
    let surface = uif_surface(
        core::ptr::null_mut(),
        0,
        width.wrapping_mul(scale),
        height.wrapping_mul(scale),
        S8,
    );
    surface.padded_height_ub | (u32::from(surface.tiling == UIF_XOR) << 31)
}

pub(crate) fn uif_pad(height: u32, fmt: u32) -> u32 {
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
    pub(crate) fn layout(width: u32, height: u32, fmt: u32, levels: u32) -> Option<Self> {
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

    pub(crate) fn surface(
        &self,
        bo: *mut Buffer,
        base: u32,
        index: u32,
        fmt: u32,
    ) -> Option<Surface> {
        let level = self.slice.get(index as usize)?;
        Some(level.surface(bo, base, fmt, if index == 0 { self.levels } else { 1 }))
    }
}

fn mapped_bytes(bo: &Buffer) -> u64 {
    if (bo.map.is_null() && !bo.client_mapped) || bo.size == u32::MAX {
        0
    } else {
        bo.size.into()
    }
}

pub(crate) struct Transfer {
    pub submit: SubmitTfu,
    pub synced: u64,
    pub skipped: u64,
}

// v3dvx_meta_common.c meta_emit_tfu_job, using V3D 7.1 fields from
// broadcom/common/v3d_tfu.h and texture formats from cle/v3d_packet.xml.
pub(crate) fn transfer(
    src: &Surface,
    dst: &Surface,
    input: &Buffer,
    output: &Buffer,
) -> Option<Transfer> {
    if src.tiling != RASTER
        || dst.tiling == RASTER
        || src.width != dst.width
        || src.height != dst.height
    {
        return None;
    }
    let bytes = cpp(src.format);
    if bytes != cpp(dst.format) || !src.stride.is_multiple_of(bytes) {
        return None;
    }
    // TFU copies equal-sized texels without interpreting the source format.
    let output_type = match bytes {
        1 => 0,   // R8
        2 => 16,  // R16F
        4 => 4,   // RGBA8
        8 => 18,  // RGBA16F
        16 => 31, // RGBA32F
        _ => return None,
    };
    let output_tiling = match dst.tiling {
        LINEARTILE => 3,
        UBLINEAR_1 => 4,
        UBLINEAR_2 => 5,
        UIF_NO_XOR => 6,
        UIF_XOR => 7,
        _ => 2, // mesa_tiling's default (raster) plus the IOC format bias
    };
    let distinct = src.bo != dst.bo;
    let mut pre = u32::from(output.no_sync);
    let mut post = u32::from(output.no_sync || output.no_post_sync);
    if distinct {
        pre |= u32::from(input.no_sync) << 1;
        post |= 2; // TFU only reads the source.
    }
    let source_bytes = if distinct { mapped_bytes(input) } else { 0 };
    let dest_bytes = mapped_bytes(output);
    let skipped =
        dest_bytes * u64::from((pre & 1) + (post & 1)) + source_bytes * u64::from(1 + (pre >> 1));
    let tile = block(dst.format);
    Some(Transfer {
        submit: SubmitTfu {
            icfg: output_type << 16, // raster input format is zero
            iia: input.offset.wrapping_add(src.offset),
            iis: src.stride / bytes,
            ica: 0,
            iua: 0,
            ioa: output.offset.wrapping_add(dst.offset),
            ios: (blocks(dst.height, tile.height.into()) << 16)
                | blocks(dst.width, tile.width.into()),
            coef: [0; 4],
            v71_ioc: (output_tiling << 12) | (dst.padded_height_ub << 16),
            bo_handles: [output.handle, if distinct { input.handle } else { 0 }, 0, 0],
            bo_pre_nosync_mask: pre,
            bo_post_nosync_mask: post,
        },
        synced: 2 * (source_bytes + dest_bytes) - skipped,
        skipped,
    })
}

pub(crate) mod draw;
pub(crate) mod finish;
pub(crate) mod pack;
pub(crate) mod render;
pub(crate) mod setup;
pub(crate) mod target;
pub(crate) mod texture;
pub(crate) mod tile;
pub(crate) mod uniform;

fn swap_rb(format: u32) -> bool {
    matches!(format, BGRA8_UNORM | BGRA8_SRGB | BGR10A2_UNORM | BGR5A1)
}
