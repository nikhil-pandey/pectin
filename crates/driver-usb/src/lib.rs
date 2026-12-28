//! RP1 xHCI handoff, PCI configuration and BAR routing for AppleUSBXHCIPCI.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod bridge;
mod ffi;
mod handoff;
