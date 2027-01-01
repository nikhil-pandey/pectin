//! UIF image geometry shared by the V3D job encoder, Metal and the pass compiler.
//!
//! Moved from graphics-v3d/src/job.rs, adapted from Mesa 26.3.2 src/broadcom/vulkan/{v3dv_image.c,
//! v3dv_limits.h} and src/broadcom/common/v3d_tiling.c via mfv3d_job.c.
//! Copyright © 2014-2017 Broadcom, © 2019-2021 Raspberry Pi Ltd.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
#![no_std]
#![forbid(unsafe_code)]

pub mod binding;
pub mod image;
pub mod transfer;

pub const PAGE_BYTES: u32 = 4096;
// A UIF row is four 256-byte blocks. The cache spans eight pages.
const CACHE_ROWS: u32 = 8 * PAGE_BYTES / 1024;
const ONE_AND_HALF_PAGES: u32 = 6;
pub const LAST_UNPADDED_ROW: u32 = CACHE_ROWS - ONE_AND_HALF_PAGES;

/// Keep the native DIV_ROUND_UP_U and ALIGN_U unsigned arithmetic at the
/// representable limits, including when callers query a size before allocation.
pub fn blocks(size: u32, unit: u32) -> u32 {
    size.wrapping_add(unit - 1) / unit
}

/// Byte-sized V3D 7.1 supertile coordinates for the fixed renderer and V3D jobs.
/// Moved from graphics-v3d/src/job/render.rs at ae766158.
#[repr(C)]
pub struct Grid {
    pub width: u32,
    pub height: u32,
    pub columns: u32,
    pub rows: u32,
}

impl Grid {
    // graphics/v3d/grid.h at 78de17a. V3D 7.1 frame coordinates are byte-sized.
    // Try a square, then grow the height before increasing the width.
    /// Use a nonzero supertile budget and the tile dimensions of a verified target.
    pub fn new(x: u32, y: u32, budget: u32) -> Self {
        let mut width = 1;
        loop {
            let columns = blocks(x, width);
            if columns <= 255 {
                for height in [width, width + 1] {
                    let rows = blocks(y, height);
                    if rows <= 255 && columns * rows <= budget {
                        return Self {
                            width,
                            height,
                            columns,
                            rows,
                        };
                    }
                }
            }
            width += 1;
        }
    }
}

pub fn align(size: u32, unit: u32) -> u32 {
    blocks(size, unit) * unit
}

pub fn padding(rows: u32) -> u32 {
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

/// Width and height of a 64-byte microtile for a V3D format (1, 2, 4, 8 or 16 bytes).
pub fn utile(cpp: u32) -> (u32, u32) {
    // Mesa v3d_utile_width/height. Each microtile holds 64 bytes.
    let utile_w = match cpp {
        1 | 2 => 8,
        4 | 8 => 4,
        _ => 2,
    };
    (utile_w, 64 / (utile_w * cpp))
}

/// Return the pitch in blocks, padded height and XOR tiling choice. Small
/// Metal stencil mips are full UIF images, unlike a V3D sampler's miptree.
pub fn uif(w: u32, h: u32, utile_w: u32, utile_h: u32) -> (u32, u32, bool) {
    let rows = blocks(h, 2 * utile_h);
    let rows = rows + padding(rows);
    (
        align(w, 8 * utile_w),
        rows.wrapping_mul(2 * utile_h),
        rows.is_multiple_of(CACHE_ROWS),
    )
}

/// S8 has one byte per texel and no compression blocks.
pub fn stencil_size(width: u32, height: u32) -> u32 {
    let (w, h) = utile(1);
    let (pitch, rows, _) = uif(width, height, w, h);
    pitch.wrapping_mul(rows)
}

/// Raster S8 loads can stall on a narrow last tile. Each image holds
/// a full padded UIF S8 plane, even at 1x1. Combined images have two
/// equal 64-byte-aligned halves for D32F and S8.
pub fn stencil_pitch(
    width: u32,
    height: u32,
    combined: bool,
    size_of_s8: impl FnOnce(u32, u32) -> u32,
) -> u32 {
    if width == 0 || height == 0 {
        return 0;
    }
    let size = size_of_s8(width, height);
    let row = size.wrapping_add(height - 1) / height;
    let minimum = if combined {
        width.wrapping_mul(4)
    } else {
        width
    };
    let pitch = row.max(minimum).wrapping_add(63) & !63;
    if combined {
        pitch.wrapping_mul(2)
    } else {
        pitch
    }
}
