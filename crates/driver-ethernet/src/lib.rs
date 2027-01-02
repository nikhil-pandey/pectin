//! RP1 GEM link settings, DMA rings, packet handling and Darwin Ethernet interface policy.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod ffi;
mod gem;
mod interface;
#[cfg(target_os = "none")]
mod registry;
mod ring;

#[cfg(test)]
mod tests;

#[cfg(target_os = "none")]
pub use registry::register_timesync;
