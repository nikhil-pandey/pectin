//! Run the queue workload with native device counters and a scripted IOKit
//! connection, independently of the offline and shader tests.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

extern crate std;

mod abi;
mod device;
mod device_ffi;
mod iokit;
mod job;
mod job_ffi;
#[allow(dead_code, reason = "the queue harness only uses the pipeline layout")]
mod shader;

const BACKENDS: &[abi::Builtin] = &[iokit::ffi::IOKIT];
