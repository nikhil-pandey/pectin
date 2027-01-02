//! Startup disk selection and shared SD, NVMe and Apple block storage policy.
#![no_std]
#![cfg_attr(native_bootdev_host, no_main)]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

#[cfg(not(native_bootdev_host))]
pub mod apple_block;
mod boot;
#[cfg(native_bootdev_host)]
mod bootdev_host;
mod fdt;
mod ffi;
mod firmware;
pub mod startup;
