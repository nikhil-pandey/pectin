//! Direct Mesa image transfers for Metal stencil regions and whole diagnostic images.
//! Mesa 26.3.2 src/util/box.h and src/broadcom/common/v3d_tiling.h.
//! Copyright © 2014 Broadcom. SPDX-License-Identifier: MIT.
//! See third_party/licenses/mesa.txt.
#![allow(
    unsafe_code,
    reason = "Mesa borrows mapped image memory during the transfer"
)]

#[cfg(any(native_command_list, feature = "diagnostic"))]
use crate::job::Surface;
use crate::job::UIF_XOR;
use core::ffi::c_void;
use core::mem::offset_of;

#[repr(C)]
struct Region {
    x: i32,
    width: i32,
    y: i32,
    height: i32,
    z: i16,
    depth: i16,
}

const _: () = {
    assert!(size_of::<Region>() == 20 && align_of::<Region>() == 4);
    assert!(offset_of!(Region, x) == 0 && offset_of!(Region, width) == 4);
    assert!(offset_of!(Region, y) == 8 && offset_of!(Region, height) == 12);
    assert!(offset_of!(Region, z) == 16 && offset_of!(Region, depth) == 18);
};

// SAFETY: Mesa v3d_tiling.h uses two byte strides, a 32-bit tiling
// enum, the pixel size and the padded height in pixels. mfv3d_shader_abi.c
// checks the pipe_box record and the two Mesa UIF mode values.
unsafe extern "C" {
    fn v3d_load_tiled_image(
        dst: *mut c_void,
        dst_stride: u32,
        src: *mut c_void,
        src_stride: u32,
        mode: u32,
        cpp: i32,
        height: u32,
        region: &Region,
    );
    fn v3d_store_tiled_image(
        dst: *mut c_void,
        dst_stride: u32,
        src: *mut c_void,
        src_stride: u32,
        mode: u32,
        cpp: i32,
        height: u32,
        region: &Region,
    );
}

struct Tiled {
    base: *mut c_void,
    stride: u32,
    padded_height: u32,
    xor: bool,
    pixel_bytes: i32,
}

impl Tiled {
    /// # Safety
    /// Retain idle, disjoint tile and raster mappings covering the selected
    /// region. Initialize the source and exclusively lend the destination.
    unsafe fn copy(&self, region: Region, raster: *mut c_void, stride: u32, store: bool) {
        let mode = if self.xor { 5 } else { 4 };
        // SAFETY: Both mappings cover the requested samples. Mesa completes
        // the transfer synchronously and retains neither pointer.
        unsafe {
            if store {
                v3d_store_tiled_image(
                    self.base,
                    self.stride,
                    raster,
                    stride,
                    mode,
                    self.pixel_bytes,
                    self.padded_height,
                    &region,
                );
            } else {
                v3d_load_tiled_image(
                    raster,
                    stride,
                    self.base,
                    self.stride,
                    mode,
                    self.pixel_bytes,
                    self.padded_height,
                    &region,
                );
            }
        }
    }
}

/// Copy stencil samples to the supplied raster rows on load or into UIF on store.
///
/// # Safety
/// Lend a complete padded UIF stencil image and disjoint raster rows for
/// the selected rectangle. Initialize the source and exclusively lend the
/// destination. The two mappings must be idle through this synchronous copy.
pub unsafe fn stencil_transfer(
    image: *mut c_void,
    dimensions: [u32; 2],
    rectangle: [u32; 4],
    rows: *mut c_void,
    pitch: u32,
    load: bool,
) {
    use pectin_graphics_layout::image::{format::S8, uif_level};

    let [width, height] = dimensions;
    let [x, y, w, h] = rectangle;
    let level = uif_level(width, height, S8);
    let tiled = Tiled {
        base: image,
        stride: level.stride,
        padded_height: level.padded_height,
        xor: level.tiling == UIF_XOR,
        pixel_bytes: 1,
    };
    let region = Region {
        x: x as i32,
        width: w as i32,
        y: y as i32,
        height: h as i32,
        z: 0,
        depth: 1,
    };
    // SAFETY: The caller covers the selected region, one byte per pixel.
    unsafe { tiled.copy(region, rows, pitch, !load) };
}

/// Copy a whole four-byte image to UIF on store, or back to the raster.
///
/// # Safety
/// Keep two idle, disjoint mappings live for the call. The UIF image
/// begins at the BO base and includes every padded row. The raster must
/// cover the same dimensions at the supplied byte stride. Initialize
/// the source and give Mesa exclusive access to the destination.
#[cfg(any(native_command_list, feature = "diagnostic"))]
pub unsafe fn transfer(image: &Surface, raster: *mut c_void, stride: u32, store: bool) {
    let region = Region {
        x: 0,
        width: image.width as i32,
        y: 0,
        height: image.height as i32,
        z: 0,
        depth: 1,
    };
    let tiled = Tiled {
        // SAFETY: The caller keeps the mapped backing buffer live.
        base: unsafe { (*image.bo).map },
        stride: image.stride,
        padded_height: image.padded_height_ub * 8,
        xor: image.tiling == UIF_XOR,
        pixel_bytes: 4,
    };
    // SAFETY: Both mappings cover the entire image.
    unsafe { tiled.copy(region, raster, stride, store) };
}
