//! Native entry points for the job encoder in graphics/v3d/mfv3d.h.

#![allow(
    unsafe_code,
    reason = "C lends descriptors and uninitialized output storage to the job encoder"
)]

use crate::abi::{Buffer, Device, SubmitTfu};
use crate::job::{self, Surface};
#[cfg(any(test, feature = "compiler-test"))]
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

// The GPU diagnostic's command decoder queries ASTC block dimensions.
// SAFETY: mfv3d.h returns the two-byte repr(C) mf_block by value.
#[cfg(any(
    not(feature = "hosted"),
    feature = "compiler-test",
    feature = "diagnostic"
))]
#[unsafe(no_mangle)]
extern "C" fn mf_format_block(format: u32) -> pectin_graphics_layout::image::Block {
    pectin_graphics_layout::image::block(format)
}

// SAFETY: Unique mfv3d.h export taking a native format value.
#[cfg(not(feature = "hosted"))]
#[unsafe(no_mangle)]
extern "C" fn mf_format_blends(format: u32) -> bool {
    job::blends(format)
}

// SAFETY: Unique mfv3d.h export taking a native format value. The V3D
// formats that support averaging four samples also support blending.
#[cfg(not(feature = "hosted"))]
#[unsafe(no_mangle)]
extern "C" fn mf_format_tlb_resolvable(format: u32) -> bool {
    job::blends(format)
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

// SAFETY: Test-only comparison against the original native texture padding.
#[cfg(test)]
#[unsafe(no_mangle)]
extern "C" fn pectin_v3d_surface_ub_pad(height: u32, format: u32) -> u32 {
    job::uif_pad(height, format)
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
#[cfg(any(test, feature = "compiler-test"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_miptree_layout(
    out: *mut Miptree,
    width: u32,
    height: u32,
    format: u32,
    levels: u32,
) -> bool {
    let tree = Miptree::layout(width, height, format, levels);
    let valid = tree.is_some();
    // SAFETY: Initialize the entire output even on failure, as mfv3d_job.c does.
    unsafe { out.write(tree.unwrap_or_default()) }
    valid
}

/// # Safety
/// Supply the initialized tree from mf_miptree_layout and a distinct, exclusive
/// mf_surface output. The caller retains ownership of the buffer.
// SAFETY: Unique mfv3d.h export with the native descriptor layouts.
#[cfg(test)]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_surface_init_miptree_level(
    out: *mut Surface,
    bo: *mut Buffer,
    base: u32,
    tree: *const Miptree,
    level: u32,
    format: u32,
) {
    // SAFETY: The tree is aligned and shared read-only for this call.
    let surface = pectin_graphics_layout::transfer::miptree_surface(
        unsafe { &*tree },
        bo,
        base,
        level,
        format,
    );
    // SAFETY: Initialize the exclusive output without reading its prior contents.
    unsafe { out.write(surface.unwrap_or_default()) }
}

/// # Safety
/// Lend two initialized, immutable mf_surface descriptors and their live
/// buffer metadata. They may share a buffer. Supply a disjoint, exclusive
/// mf_submit_tfu output. No mappings are read and no work is submitted.
// SAFETY: Unique mfv3d.h export with the native descriptor layouts.
#[cfg(any(test, feature = "compositor-test", feature = "prepared-test"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_tfu_raster_to_uif(
    _dev: *mut Device,
    src: *const Surface,
    dst: *const Surface,
    out: *mut SubmitTfu,
) -> bool {
    // SAFETY: Both input surfaces remain stable until this call returns.
    let (src, dst) = unsafe { (&*src, &*dst) };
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
