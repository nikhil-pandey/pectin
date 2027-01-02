//! RP1 pin selection, mux settings, edge events and expansion bus request checks.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

#[cfg(target_os = "none")]
mod bus;
#[cfg(target_os = "none")]
mod console;
#[cfg(target_os = "none")]
mod controller;
mod events;
mod ffi;
#[cfg(target_os = "none")]
pub mod interrupts;
mod pins;
mod requests;

#[cfg(target_os = "none")]
pub use console::{Console, prepare_console};
pub use pins::{Pin, Region, Register, Registers};

#[cfg(test)]
mod tests;
