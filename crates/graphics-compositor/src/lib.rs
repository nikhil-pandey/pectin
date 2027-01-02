//! Compositor for Pectin.

#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(any(test, native_window_test, panic = "unwind"))]
extern crate std;

// The embedded V3D backend owns the abort handler for the ARM64e slice.
use pectin_graphics_v3d::compositor as v3d;

#[cfg(native_failure_test)]
use drawing_ffi::failure_test::now_ns;
#[cfg(not(native_failure_test))]
use v3d::now_ns;

mod batch;
mod color;
mod color_ffi;
mod color_nir;
mod compositor;
mod damage;
mod damage_ffi;
mod display;
#[path = "draw_plan_ffi/job.rs"]
mod draw_job;
mod draw_plan;
mod draw_plan_ffi;
mod drawing;
mod drawing_ffi;
mod entry_ffi;
mod flight;
mod flight_ffi;
mod fragment;
mod geometry;
mod geometry_ffi;
mod locks;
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
// The stream test owns its process-wide locks and worker.
#[cfg(not(test))]
mod stream;
#[cfg(not(test))]
mod stream_ffi;
mod submission;
mod texture;
#[cfg(not(test))]
mod tint;
mod upload_ffi;
mod validation;
mod vertex;

/// Direct access for render passes in the shared renderer archive.
pub mod compiler {
    pub use crate::batch::SurfaceRef;
    pub use crate::damage::Damage;
    #[cfg(not(test))]
    pub use crate::damage_ffi::DamageSink;
    #[cfg(native_shared_jobs)]
    pub use crate::drawing_ffi::shared;
    pub use crate::entry_ffi::{join, submit, submit_before, submit_others};
}
