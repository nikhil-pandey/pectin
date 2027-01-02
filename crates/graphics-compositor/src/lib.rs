//! Compositor for Pectin.

#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(any(test, panic = "unwind"))]
extern crate std;

// The embedded V3D backend owns the abort handler for the ARM64e slice.
use pectin_graphics_v3d::compositor as v3d;

#[cfg(native_failure_test)]
use drawing_ffi::failure_test::now_ns;
#[cfg(all(not(native_failure_test), not(feature = "comparison")))]
use v3d::now_ns;

mod batch;
mod color;
mod color_ffi;
mod color_nir;
#[cfg(feature = "comparison")]
#[path = "../comparison/mod.rs"]
mod comparison;
mod compositor;
mod damage;
mod damage_ffi;
mod display;
mod display_ffi;
#[path = "draw_plan_ffi/job.rs"]
mod draw_job;
mod draw_plan;
mod draw_plan_ffi;
mod drawing;
mod drawing_ffi;
#[cfg(not(feature = "comparison"))]
mod entry_ffi;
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
mod receipt_ffi;
mod recording;
mod recording_ffi;
#[cfg(test)]
#[path = "draw_plan/records_test.rs"]
mod records_test;
mod rings;
mod runtime;
mod runtime_ffi;
mod scanout;
mod scanout_ffi;
mod schedule;
mod stage;
mod storage;
mod storage_ffi;
// The stream test links native locks in its own process.
#[cfg(not(test))]
mod stream;
#[cfg(not(test))]
mod stream_ffi;
mod submission;
mod texture;
mod upload_ffi;
mod validation;
mod vertex;

/// Direct access for render passes in the shared renderer archive.
#[cfg(not(feature = "comparison"))]
pub mod compiler {
    pub use crate::batch::SurfaceRef;
    pub use crate::damage::Damage;
    pub use crate::entry_ffi::{join, submit, submit_before, submit_others};
}
