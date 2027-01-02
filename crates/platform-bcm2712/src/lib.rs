//! BCM2712 board identity and shared always-on GPIO access.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

pub mod aon;

// The LED and SD drivers link only the shared Rust GPIO code. The board
// archive supplies the native identity entry points and its own panic trap.
#[cfg(feature = "board")]
mod ffi;
#[cfg(feature = "board")]
mod firmware;
#[cfg(feature = "board")]
mod identity;
