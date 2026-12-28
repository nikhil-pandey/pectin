//! Shared PCIe windows, RP1 discovery and interrupt routing.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod endpoint;
mod ffi;
mod firmware;
mod msi;
mod pcie;
