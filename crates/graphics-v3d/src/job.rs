//! V3D 7.1 image layout and texture transfers, translated from mfv3d_job.c.
//!
//! Adapted from Mesa 26.3.2 src/broadcom/vulkan/{v3dv_image.c, v3dv_limits.h,
//! v3dvx_formats.c, v3dvx_meta_common.c} and src/broadcom/common/v3d_tiling.c.
//! Copyright © 2014-2017 Broadcom, © 2019-2021 Raspberry Pi Ltd.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

#![forbid(unsafe_code)]

use format::*;
#[cfg(not(test))]
pub(crate) use pectin_graphics_layout::image::uif_size;
pub use pectin_graphics_layout::image::{RASTER, UIF_XOR};
pub(crate) use pectin_graphics_layout::image::{UIF_NO_XOR, format, uif_pad};
pub use pectin_graphics_layout::transfer::Surface;
pub(crate) use pectin_graphics_layout::transfer::{raster_surface, uif_surface};
use pectin_graphics_layout::{align, blocks};

pub(crate) mod draw;
pub(crate) mod finish;
pub(crate) mod pack;
pub(crate) mod render;
mod rgb9e5;
pub(crate) mod setup;
pub(crate) mod target;
pub(crate) mod texture;
pub(crate) mod tile;
pub(crate) mod uniform;

fn swap_rb(format: u32) -> bool {
    matches!(format, BGRA8_UNORM | BGRA8_SRGB | BGR10A2_UNORM | BGR5A1)
}
