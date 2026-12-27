//! Metal compute and render compiler support.

#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod coarsen;
mod coarsen_ffi;
mod compiler;
mod compiler_ffi;
mod pass;
mod pass_ffi;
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
mod zstd_stubs;
