//! Startup disk selection and shared SD, NVMe and Apple block storage policy.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod block;
mod boot;
mod fdt;
mod ffi;
mod firmware;
mod gpt;
