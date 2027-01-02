//! Build the scanout workload independently of the GPU and shader runtimes.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

extern crate std;

mod damage;
mod damage_ffi;
#[path = "geometry/primitives.rs"]
mod geometry;
