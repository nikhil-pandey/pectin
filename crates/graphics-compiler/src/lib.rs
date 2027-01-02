//! Metal compute and render compiler support.

#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

// The deployment archive supplies both renderers. Resolve their V3D
// dependency once so job tracking and shader state stay process-wide.
use pectin_graphics_compositor as _;

mod coarsen;
mod coarsen_ffi;
mod compiler;
mod compiler_ffi;
#[cfg(native_mfcs_test)]
mod mfcs_test;
mod nir_ffi;
mod pass;
mod pass_ffi;
#[cfg(native_pipeline_test)]
mod pipeline_test;
mod render;
mod render_ffi;
mod resources;
mod sampling_nir;
mod schedule;
mod schedule_ffi;
mod shadow;
mod shadow_ffi;
mod specialization;
mod texture;
mod texture_ffi;
mod tmu_ffi;
