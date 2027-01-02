//! Build the portable compositor workloads independently of the GPU and shader runtimes.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

extern crate std;

use pectin_graphics_pipeline_target as v3d;

mod batch;
#[allow(
    dead_code,
    reason = "the renderer consumes the remaining format constants and mapped upload checks"
)]
mod compositor;
mod damage;
mod damage_ffi;
#[path = "drawing_ffi/descriptor.rs"]
mod descriptor;
#[path = "geometry/primitives.rs"]
mod geometry;
#[allow(
    dead_code,
    reason = "only the renderer needs the vertex and job fields"
)]
#[path = "drawing_ffi/inputs.rs"]
mod inputs;
#[path = "drawing_ffi/parameters.rs"]
mod parameters;
mod params;
mod params_ffi;
#[allow(dead_code, reason = "the recording workload checks picture hashing")]
mod picture;
mod pipeline;
#[path = "upload_ffi/planes.rs"]
mod planes;
mod rings;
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
    dead_code,
    reason = "the renderer builds the CPU image after texture validation"
)]
mod validation;
