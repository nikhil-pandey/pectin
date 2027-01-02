//! Pi NVRAM bank, XNU controller methods and startup registration.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod bank;
mod controller;
mod ffi;

pub use controller::register;
