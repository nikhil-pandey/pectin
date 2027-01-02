//! V3D 7.1 surfaces and texture transfers from mfv3d_job.c and mfv3d.h.
//! Moved from graphics-v3d/src/{job,abi}.rs at 28024b1 for the Metal compiler.
//!
//! Adapted from Mesa 26.3.2 src/broadcom/vulkan/{v3dv_image.c, v3dv_limits.h,
//! v3dvx_formats.c, v3dvx_meta_common.c} and src/broadcom/common/v3d_tiling.c.
//! Copyright © 2014-2017 Broadcom, © 2019-2021 Raspberry Pi Ltd.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

#![forbid(unsafe_code)]

use crate::blocks;
use crate::image::{
    LINEARTILE, Level, Miptree, RASTER, UBLINEAR_1, UBLINEAR_2, UIF_NO_XOR, UIF_XOR, block, cpp,
    uif_level,
};
use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};

#[repr(C)]
#[derive(Default)]
pub struct Buffer {
    pub handle: u32,
    pub offset: u32,
    pub size: u32,
    pub map: *mut c_void,
    pub no_sync: bool,
    pub no_post_sync: bool,
    pub client_mapped: bool,
    pub shared_read: bool,
    pub binning: bool,
    pub upload_bytes: u32,
    pub name: [u8; 32],
    pub surface_id: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SubmitTfu {
    pub icfg: u32,
    pub iia: u32,
    pub iis: u32,
    pub ica: u32,
    pub iua: u32,
    pub ioa: u32,
    pub ios: u32,
    pub coef: [u32; 4],
    pub v71_ioc: u32,
    pub bo_handles: [u32; 4],
    pub bo_pre_nosync_mask: u32,
    pub bo_post_nosync_mask: u32,
}

const _: () = {
    assert!(size_of::<Buffer>() == 72 && align_of::<Buffer>() == 8);
    assert!(offset_of!(Buffer, handle) == 0);
    assert!(offset_of!(Buffer, offset) == 4);
    assert!(offset_of!(Buffer, size) == 8);
    assert!(offset_of!(Buffer, map) == 16);
    assert!(offset_of!(Buffer, no_sync) == 24);
    assert!(offset_of!(Buffer, name) == 36);
    assert!(offset_of!(Buffer, surface_id) == 68);
    assert!(size_of::<SubmitTfu>() == 72 && align_of::<SubmitTfu>() == 4);
    assert!(offset_of!(SubmitTfu, icfg) == 0 && offset_of!(SubmitTfu, iis) == 8);
    assert!(offset_of!(SubmitTfu, ios) == 24 && offset_of!(SubmitTfu, v71_ioc) == 44);
};

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Surface {
    pub bo: *mut Buffer,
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

/// Shared by the retained Metal pass and each V3D job (mf_rt_target).
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct RenderTarget {
    pub surf: Surface,
    pub load: u32,
    pub store: bool,
    pub clear: [f64; 4],
    pub resolve: Surface,
    pub layer_stride: u32,
}

/// One depth or stencil aspect of the job (mf_zs_target).
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct DepthTarget {
    pub surf: Surface,
    pub layer_stride: u32,
    pub load: bool,
    pub store: bool,
}

const _: () = {
    assert!(size_of::<RenderTarget>() == 128 && align_of::<RenderTarget>() == 8);
    assert!(offset_of!(RenderTarget, surf) == 0 && offset_of!(RenderTarget, load) == 40);
    assert!(offset_of!(RenderTarget, store) == 44 && offset_of!(RenderTarget, clear) == 48);
    assert!(
        offset_of!(RenderTarget, resolve) == 80 && offset_of!(RenderTarget, layer_stride) == 120
    );
    assert!(size_of::<DepthTarget>() == 48 && align_of::<DepthTarget>() == 8);
    assert!(offset_of!(DepthTarget, surf) == 0 && offset_of!(DepthTarget, layer_stride) == 40);
    assert!(offset_of!(DepthTarget, load) == 44 && offset_of!(DepthTarget, store) == 45);
};

impl RenderTarget {
    pub fn loaded(&self) -> bool {
        self.load == 1 // MF_LOAD_LOAD
    }

    pub fn stored(&self) -> bool {
        !self.surf.bo.is_null() && self.store
    }

    pub fn resolves(&self) -> bool {
        !self.resolve.bo.is_null()
    }
}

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

pub fn raster_surface(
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

pub fn uif_surface(bo: *mut Buffer, offset: u32, width: u32, height: u32, fmt: u32) -> Surface {
    level_surface(&uif_level(width, height, fmt), bo, offset, fmt, 0)
}

/// The base slice always carries the complete mip count.
pub fn miptree_base(tree: &Miptree, bo: *mut Buffer, base: u32, fmt: u32) -> Surface {
    level_surface(&tree.slice[0], bo, base, fmt, tree.levels)
}

pub fn miptree_surface(
    tree: &Miptree,
    bo: *mut Buffer,
    base: u32,
    index: u32,
    fmt: u32,
) -> Option<Surface> {
    if index == 0 {
        return Some(miptree_base(tree, bo, base, fmt));
    }
    let level = tree.slice.get(index as usize)?;
    Some(level_surface(level, bo, base, fmt, 1))
}

fn mapped_bytes(bo: &Buffer) -> u64 {
    if (bo.map.is_null() && !bo.client_mapped) || bo.size == u32::MAX {
        0
    } else {
        bo.size.into()
    }
}

pub struct Transfer {
    pub submit: SubmitTfu,
    pub synced: u64,
    pub skipped: u64,
}

// v3dvx_meta_common.c meta_emit_tfu_job, using V3D 7.1 fields from
// broadcom/common/v3d_tfu.h and texture formats from cle/v3d_packet.xml.
pub fn transfer(src: &Surface, dst: &Surface, input: &Buffer, output: &Buffer) -> Option<Transfer> {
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

impl Transfer {
    /// Report synchronization bytes before any caller-specific mask changes.
    /// The V3D backend owns the counters for every client of the device.
    pub fn record_sync(&self, record: impl FnOnce(u64, u64, u64, u32, u32)) {
        if self.synced != 0 || self.skipped != 0 {
            record(0, self.synced, self.skipped, 0, 0);
        }
    }
}
