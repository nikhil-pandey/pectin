//! V3D memory, job submission, utilization, completion and recovery policies.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

#[cfg(feature = "native")]
mod ffi;
#[cfg(feature = "native")]
mod memory;
pub mod performance;
#[cfg(feature = "native")]
mod queue;
#[cfg(feature = "native")]
mod recovery;
#[cfg(feature = "native")]
mod service;
#[cfg(feature = "native")]
mod submission;

#[cfg(test)]
#[cfg(feature = "native")]
mod tests;

#[cfg(feature = "report")]
pub mod report;
