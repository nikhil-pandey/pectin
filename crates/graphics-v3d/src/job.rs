//! V3D 7.1 image layout and texture transfers, translated from mfv3d_job.c.
//!
//! Adapted from Mesa 26.3.2 src/broadcom/vulkan/{v3dv_image.c, v3dv_limits.h,
//! v3dvx_formats.c, v3dvx_meta_common.c} and src/broadcom/common/v3d_tiling.c.
//! Copyright © 2014-2017 Broadcom, © 2019-2021 Raspberry Pi Ltd.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

#![forbid(unsafe_code)]

use crate::abi::{Buffer, SubmitTfu};
use core::mem::{align_of, offset_of, size_of};
use format::*;
pub(crate) use pectin_graphics_layout::image::{
    Block, Miptree, blends, block, cpp, format, uif_pad, uif_size,
};
use pectin_graphics_layout::image::{
    LINEARTILE, Level, UBLINEAR_1, UBLINEAR_2, UIF_NO_XOR, uif_level,
};
pub use pectin_graphics_layout::image::{RASTER, UIF_XOR};
use pectin_graphics_layout::{align, blocks};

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

const _: () = {
    assert!(size_of::<Surface>() == 40 && align_of::<Surface>() == 8);
    assert!(offset_of!(Surface, bo) == 0);
    assert!(offset_of!(Surface, offset) == 8);
    assert!(offset_of!(Surface, width) == 12 && offset_of!(Surface, height) == 16);
    assert!(offset_of!(Surface, stride) == 20 && offset_of!(Surface, padded_height_ub) == 24);
    assert!(offset_of!(Surface, tiling) == 28);
    assert!(offset_of!(Surface, format) == 32);
    assert!(offset_of!(Surface, levels) == 36);
};

fn level_surface(level: &Level, bo: *mut Buffer, base: u32, format: u32, levels: u32) -> Surface {
    Surface {
        bo,
        offset: base.wrapping_add(level.offset),
        width: level.width,
        height: level.height,
        stride: level.stride,
        padded_height_ub: level.padded_height_ub(format),
        tiling: level.tiling,
        format,
        levels,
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

pub(crate) fn uif_surface(
    bo: *mut Buffer,
    offset: u32,
    width: u32,
    height: u32,
    fmt: u32,
) -> Surface {
    level_surface(&uif_level(width, height, fmt), bo, offset, fmt, 0)
}

pub(crate) fn miptree_surface(
    tree: &Miptree,
    bo: *mut Buffer,
    base: u32,
    index: u32,
    fmt: u32,
) -> Option<Surface> {
    let level = tree.slice.get(index as usize)?;
    Some(level_surface(
        level,
        bo,
        base,
        fmt,
        if index == 0 { tree.levels } else { 1 },
    ))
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
