//! BCM2712 VideoCore property channel and clock policy.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod clock;
mod decoder;
mod display;
mod ffi;
mod property;
mod telemetry;

#[cfg(test)]
mod tests;
