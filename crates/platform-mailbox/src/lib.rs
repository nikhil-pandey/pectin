//! BCM2712 VideoCore property channel and clock policy.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod clock;
mod decoder;
mod ffi;
mod telemetry;

pub use clock::{Range, Rates};
pub use ffi::channel;
use pectin_platform_mailbox_channel::property;
pub use telemetry::{Startup, Telemetry, probe, transition};

#[cfg(test)]
mod tests;
