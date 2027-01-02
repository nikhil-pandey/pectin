//! HDMI audio format negotiation, transport and packet ownership.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod ffi;
mod format;
mod link;
mod loan;
mod sink;
mod stream;
mod transport;
mod volume;
