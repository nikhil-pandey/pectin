//! HDMI audio format negotiation, transport and packet ownership.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

pub mod generation;
pub mod hdmi;

#[cfg(feature = "native")]
mod ffi;
#[cfg(feature = "native")]
mod format;
#[cfg(feature = "native")]
mod link;
#[cfg(feature = "native")]
mod loan;
#[cfg(feature = "native")]
mod sink;
#[cfg(feature = "native")]
mod stream;
#[cfg(feature = "native")]
mod transport;
#[cfg(feature = "native")]
mod volume;
