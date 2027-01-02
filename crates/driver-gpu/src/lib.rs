//! V3D memory, job submission, utilization, completion and recovery policies.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod ffi;
mod memory;
mod performance;
mod queue;
mod recovery;
mod service;
mod submission;

#[cfg(test)]
mod tests;
