//! Portable parts of the Metal plug-in, separate from the hosted shader compiler.
#![no_std]
#![deny(
    unsafe_code,
    unsafe_op_in_unsafe_fn,
    clippy::undocumented_unsafe_blocks
)]

#[cfg(any(test, panic = "unwind", feature = "fixed-scene"))]
extern crate std;

// Keep the hosted panic runtime and its thread-local storage out of the ARM64e slice.
#[cfg(all(not(test), panic = "abort", not(feature = "fixed-scene")))]
#[panic_handler]
#[allow(
    unsafe_code,
    reason = "libSystem supplies abort for the native plug-in"
)]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: C's abort(void) takes no arguments and never returns.
    unsafe extern "C" {
        safe fn abort() -> !;
    }
    abort()
}

mod attachment;
mod attachment_ffi;
mod bitmap;
mod bitmap_ffi;
mod blur;
mod blur_ffi;
mod capabilities;
mod capabilities_ffi;
mod copy;
mod copy_ffi;
mod descriptor;
mod desktop;
mod desktop_ffi;
mod diagnostics;
#[cfg(not(test))]
mod diagnostics_ffi;
mod display;
mod display_ffi;
mod draw;
mod draw_ffi;
mod encoder;
mod encoder_ffi;
mod fixed_compute;
mod fixed_draw;
mod fixed_draw_ffi;
mod fixed_geometry;
mod fixed_geometry_ffi;
mod fixed_pass;
mod fixed_pass_ffi;
mod fixed_texture;
mod fixed_texture_ffi;
mod fragment;
mod heap;
mod heap_ffi;
mod integral;
mod integral_ffi;
mod kernel;
mod kernel_ffi;
mod layer;
mod layer_ffi;
mod math_ffi;
mod metallib;
mod metallib_ffi;
mod pipeline;
mod pipeline_ffi;
mod pixels;
mod pixels_ffi;
mod raster;
mod raster_ffi;
mod recording;
mod recording_ffi;
mod sampling;
mod sampling_ffi;
mod surface;
mod surface_ffi;
mod texture;
mod texture_choice_ffi;
mod texture_ffi;
mod transfer;
mod transfer_ffi;
mod uniform;
mod uniform_ffi;
mod vertex;
mod vertex_ffi;
mod view;
mod window;
mod window_ffi;
