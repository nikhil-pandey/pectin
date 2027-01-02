//! Direct Mesa image transfers for the GPU diagnostic and offline command lists.
//! Mesa 26.3.2 src/util/box.h and src/broadcom/common/v3d_tiling.h.
//! Copyright © 2014 Broadcom. SPDX-License-Identifier: MIT.
//! See third_party/licenses/mesa.txt.
#![allow(
    unsafe_code,
    reason = "Mesa borrows mapped image memory during the transfer"
)]

use crate::job::{Surface, UIF_XOR};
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
// enum, the pixel size and the padded height in pixels. decoder_abi.c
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

/// Copy a whole four-byte image to UIF on store, or back to the raster.
///
/// # Safety
/// Keep two idle, disjoint mappings live for the call. The UIF image
/// begins at the BO base and includes every padded row. The raster must
/// cover the same dimensions at the supplied byte stride. Initialize
/// the source and give Mesa exclusive access to the destination.
pub unsafe fn transfer(image: &Surface, raster: *mut c_void, stride: u32, store: bool) {
    let region = Region {
        x: 0,
        width: image.width as i32,
        y: 0,
        height: image.height as i32,
        z: 0,
        depth: 1,
    };
    let mode = if image.tiling == UIF_XOR { 5 } else { 4 };
    let height = image.padded_height_ub * 8;
    // SAFETY: Both mappings cover this whole region. Mesa completes
    // the transfer synchronously and retains neither pointer.
    unsafe {
        let tiled = (*image.bo).map;
        if store {
            v3d_store_tiled_image(
                tiled,
                image.stride,
                raster,
                stride,
                mode,
                4,
                height,
                &region,
            );
        } else {
            v3d_load_tiled_image(
                raster,
                stride,
                tiled,
                image.stride,
                mode,
                4,
                height,
                &region,
            );
        }
    }
}
