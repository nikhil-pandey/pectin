//! RP1 xHCI handoff, PCI configuration, BAR routing and DMA ranges for AppleUSBXHCIPCI.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod bridge;
mod dma;
mod ffi;
mod handoff;
