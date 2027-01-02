//! Native entry points for the job encoder in graphics/v3d/mfv3d.h.

#![allow(
    unsafe_code,
    reason = "C lends descriptors and uninitialized output storage to the job encoder"
)]

use crate::abi::Buffer;
#[cfg(any(not(test), feature = "prepared-test"))]
use crate::abi::Device;
#[cfg(any(not(test), native_device_test, feature = "prepared-test"))]
use crate::abi::SubmitTfu;
use crate::job::{self, Surface};
#[cfg(any(native_device_test, feature = "compiler-test"))]
use pectin_graphics_layout::image::Miptree;

// The standalone archive exposes individual format and coverage queries.
// The hosted compiler fixtures also inspect selected mip layouts directly.
// SAFETY: Each symbol below uniquely implements the same-named mfv3d.h
// function. Format and tiling enums use the native 32-bit integer ABI.
#[cfg(any(not(feature = "hosted"), feature = "compiler-test"))]
#[unsafe(no_mangle)]
extern "C" fn mf_format_cpp(format: u32) -> u32 {
    pectin_graphics_layout::image::cpp(format)
}

// Native command decoder fixtures still query block dimensions individually.
// SAFETY: mfv3d.h returns the two-byte repr(C) mf_block by value.
#[cfg(any(not(feature = "hosted"), feature = "compiler-test"))]
#[unsafe(no_mangle)]
extern "C" fn mf_format_block(format: u32) -> pectin_graphics_layout::image::Block {
    pectin_graphics_layout::image::block(format)
}

// SAFETY: Unique mfv3d.h export with scalar arguments.
#[cfg(any(not(feature = "hosted"), feature = "compiler-test"))]
#[unsafe(no_mangle)]
extern "C" fn mf_surface_uif_size_fmt(width: u32, height: u32, format: u32) -> u32 {
    job::uif_size(width, height, format)
}

// SAFETY: Unique mfv3d.h export with scalar arguments.
#[unsafe(no_mangle)]
extern "C" fn mf_surface_uif_size(width: u32, height: u32) -> u32 {
    job::uif_size(width, height, job::format::RGBA8_UNORM)
}

/// # Safety
/// Lend an exclusive, aligned mf_surface output. The buffer token is copied,
/// and its owner must keep it alive for the surface's subsequent uses.
// SAFETY: Unique mfv3d.h export with the native descriptor layout.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_surface_init_uif(
    out: *mut Surface,
    bo: *mut Buffer,
    offset: u32,
    width: u32,
    height: u32,
    format: u32,
) {
    let surface = job::uif_surface(bo, offset, width, height, format);
    // SAFETY: The caller lends a writable slot without promising initialization.
    unsafe { out.write(surface) }
}

/// # Safety
/// Lend an exclusive, aligned mf_surface output. Keep the buffer alive for
/// all subsequent accesses through this surface.
// SAFETY: Unique mfv3d.h export with the native descriptor layout.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_surface_init_raster(
    out: *mut Surface,
    bo: *mut Buffer,
    offset: u32,
    width: u32,
    height: u32,
    stride: u32,
    format: u32,
) {
    let surface = job::raster_surface(bo, offset, width, height, stride, format);
    // SAFETY: As in mf_surface_init_uif, out may be uninitialized.
    unsafe { out.write(surface) }
}

/// # Safety
/// Lend an exclusive, aligned mf_miptree output for the duration of the call.
// SAFETY: Unique mfv3d.h export with the native descriptor layout.
#[cfg(feature = "compiler-test")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_miptree_layout(
    out: *mut Miptree,
    width: u32,
    height: u32,
    format: u32,
    levels: u32,
) -> bool {
    // SAFETY: The lent storage is writable even when uninitialized.
    unsafe { write_miptree(&mut *out.cast(), width, height, format, levels) }
}

#[cfg(any(native_device_test, feature = "compiler-test"))]
pub(crate) fn write_miptree(
    out: &mut core::mem::MaybeUninit<Miptree>,
    width: u32,
    height: u32,
    format: u32,
    levels: u32,
) -> bool {
    let tree = Miptree::layout(width, height, format, levels);
    let valid = tree.is_some();
    // Initialize the entire output even on failure.
    out.write(tree.unwrap_or_default());
    valid
}

/// # Safety
/// Lend two initialized, immutable mf_surface descriptors and their live
/// buffer metadata. They may share a buffer. Supply a disjoint, exclusive
/// mf_submit_tfu output. No mappings are read and no work is submitted.
// SAFETY: Unique mfv3d.h export with the native descriptor layouts.
#[cfg(feature = "prepared-test")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_tfu_raster_to_uif(
    _dev: *mut Device,
    src: *const Surface,
    dst: *const Surface,
    out: *mut SubmitTfu,
) -> bool {
    // SAFETY: Both surface descriptors and their BOs stay live through this call.
    unsafe { encode_tfu(&*src, &*dst, out) }
}

/// # Safety
/// Keep the source and destination BOs live through encoding and provide
/// separate, exclusively writable storage for an accepted descriptor.
#[cfg(any(native_device_test, feature = "prepared-test"))]
pub(crate) unsafe fn encode_tfu(src: &Surface, dst: &Surface, out: *mut SubmitTfu) -> bool {
    // SAFETY: The owner keeps any non-null buffer records initialized and
    // shared read-only. Only the transfer metadata is used.
    let (Some(input), Some(output)) = (unsafe { (src.bo.as_ref(), dst.bo.as_ref()) }) else {
        return false;
    };
    let Some(transfer) = pectin_graphics_layout::transfer::transfer(src, dst, input, output) else {
        return false;
    };
    // SAFETY: The caller lends the entire output. Leave it untouched on rejection.
    unsafe { out.write(transfer.submit) }
    transfer.record_sync(crate::device_ffi::record_sync);
    true
}

#[cfg(not(test))]
/// # Safety
/// Supply a live device with a synchronous TFU backend. Both BOs must
/// cover the transfer and have no conflicting CPU or GPU access.
pub(crate) unsafe fn submit_tfu(dev: *mut Device, submit: &SubmitTfu) -> bool {
    // SAFETY: The backend borrows the descriptor only through submission.
    // A client-supplied table may override the built-in callbacks.
    unsafe {
        let ops = &*(*dev).ops;
        let backend = (*dev).backend;
        match ops.builtin() {
            Some(builtin) => (builtin.submit_tfu)(backend, submit),
            None => ops.submit_tfu.expect("backend has TFU")(backend, submit),
        }
    }
}

pub(crate) mod draw;
pub(crate) mod finish;
mod pack;
pub(crate) mod render;
pub(crate) mod setup;
