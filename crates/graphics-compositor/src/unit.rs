//! Build the portable compositor workloads independently of the GPU and shader runtimes.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

extern crate std;

mod damage;
mod damage_ffi;
#[path = "geometry/primitives.rs"]
mod geometry;
#[allow(dead_code, reason = "the recording workload checks picture hashing")]
mod picture;
mod rings;
mod schedule;
#[allow(
    dead_code,
    reason = "slot initialization belongs to the runtime workload"
)]
mod submission;
