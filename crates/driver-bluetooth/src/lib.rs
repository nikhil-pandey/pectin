//! CYW43455 Bluetooth firmware handoff, H4 framing and controller reports.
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
