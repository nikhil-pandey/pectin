//! Compositor for Pectin.

#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(any(test, panic = "unwind"))]
extern crate std;

// Keep the hosted panic runtime and its thread-local storage out of the ARM64e slice.
#[cfg(all(not(test), panic = "abort"))]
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

mod batch;
mod color;
mod color_nir;
#[cfg(feature = "comparison")]
#[path = "../comparison/mod.rs"]
mod comparison;
mod compositor;
mod damage;
mod damage_ffi;
mod display;
mod display_ffi;
mod draw_plan;
mod draw_plan_ffi;
mod drawing;
mod drawing_ffi;
mod flight;
mod flight_ffi;
mod fragment;
mod geometry;
mod geometry_ffi;
mod order;
mod order_ffi;
mod params;
mod params_ffi;
mod picture;
mod pipeline;
mod pipeline_ffi;
mod pool;
mod pool_ffi;
mod recording;
mod recording_ffi;
mod rings;
mod runtime;
mod runtime_ffi;
mod scanout;
mod scanout_ffi;
mod schedule;
mod stage;
mod stage_ffi;
mod storage;
mod storage_ffi;
mod stream;
mod stream_ffi;
mod submission;
mod texture;
mod upload_ffi;
mod validation;
mod validation_ffi;
mod vertex;
