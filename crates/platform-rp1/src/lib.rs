//! Shared PCIe windows, RP1 discovery and interrupt routing.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

use pectin_platform_pcie as pcie;

#[cfg(test)]
mod boot;
mod console;
mod endpoint;
mod ffi;
mod firmware;
mod msi;
