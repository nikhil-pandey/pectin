//! Startup disk selection and shared SD, NVMe and Apple block storage policy.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

#[cfg(feature = "apple-block")]
pub mod apple_block;
#[cfg(any(feature = "native", test))]
mod boot;
#[cfg(any(feature = "native", test))]
mod fdt;
#[cfg(any(feature = "native", test))]
mod ffi;
#[cfg(any(feature = "native", test))]
mod firmware;
