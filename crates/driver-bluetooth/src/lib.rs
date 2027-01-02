//! CYW43455 Bluetooth firmware, H4 framing, serial sessions and worker scheduling.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod boot;
mod ffi;
mod h4;
mod hcd;
mod port;
mod ring;
mod session;
mod worker;

#[cfg(test)]
mod tests;

pub use ffi::register::register;
