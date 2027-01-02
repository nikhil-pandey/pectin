//! Build the portable compositor workloads independently of the GPU and shader runtimes.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

extern crate std;

mod v3d {
    pub(crate) use crate::geometry_test::{blur_uif_bytes, cover_job};
    pub(crate) use pectin_graphics_pipeline_target::PipelineTarget;
}

mod upload_ffi {
    pub(crate) use crate::planes::Upload;
}

mod drawing_ffi {
    pub(crate) use crate::inputs;
}

#[path = "order_ffi/access.rs"]
mod access;
mod batch;
#[path = "drawing_ffi/blur.rs"]
mod blur;
#[allow(
    unsafe_code,
    dead_code,
    reason = "project native texture descriptors without linking device transfers"
)]
#[path = "drawing_ffi/client.rs"]
mod client;
#[allow(
    dead_code,
    reason = "the renderer consumes the remaining format constants and mapped upload checks"
)]
mod compositor;
mod damage;
mod damage_ffi;
#[path = "drawing_ffi/descriptor.rs"]
mod descriptor;
use descriptor::Source;
#[allow(
    dead_code,
    reason = "the renderer consumes display pairing and conversion plans"
)]
mod display;
#[path = "draw_plan_ffi/job.rs"]
mod draw_job;
#[allow(
    dead_code,
    reason = "remaining entry points are used by the native renderer"
)]
mod draw_plan;
#[allow(
    dead_code,
    reason = "the native backend owns draw submission and logging"
)]
mod drawing;
#[path = "drawing/tests.rs"]
mod drawing_test;
#[allow(
    dead_code,
    reason = "device submission and waits require the native backend"
)]
mod flight;
mod geometry;
#[allow(
    dead_code,
    reason = "the renderer also reads texture identities for target switches"
)]
mod geometry_ffi;
#[path = "geometry/tests.rs"]
mod geometry_test;
#[allow(
    dead_code,
    reason = "only the renderer needs the vertex and job fields"
)]
#[path = "drawing_ffi/inputs.rs"]
pub(crate) mod inputs;
#[allow(
    dead_code,
    reason = "native job operations consume the order controller"
)]
mod order;
#[path = "drawing_ffi/parameters.rs"]
mod parameters;
mod params;
mod params_ffi;
mod picture;
mod pipeline;
#[path = "upload_ffi/planes.rs"]
mod planes;
#[allow(
    dead_code,
    reason = "pool operations also use the native job controller"
)]
mod pool;
mod receipt_ffi;
#[allow(
    dead_code,
    reason = "the controller owns submission and failure callbacks"
)]
mod recording;
#[cfg(test)]
#[path = "draw_plan/records_test.rs"]
mod records_test;
mod rings;
#[allow(
    dead_code,
    reason = "startup and diagnostics require the native backend"
)]
mod runtime;
mod scanout;
mod schedule;
#[allow(
    dead_code,
    reason = "the shader builders consume the remaining stage constants"
)]
mod stage;
#[allow(
    dead_code,
    reason = "allocation and native uploads require the renderer"
)]
mod storage;
#[allow(
    dead_code,
    reason = "slot initialization belongs to the runtime workload"
)]
mod submission;
#[allow(
    unsafe_code,
    dead_code,
    reason = "read the active fields of a native surface descriptor"
)]
#[path = "drawing_ffi/surface.rs"]
mod surface;
#[allow(
    dead_code,
    reason = "the renderer builds the CPU image after texture validation"
)]
mod validation;
