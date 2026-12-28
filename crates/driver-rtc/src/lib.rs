//! DA9091 real-time clock and battery policy for the Pi 5.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod battery;
mod clock;
mod ffi;
mod mailbox;

#[cfg(test)]
mod tests;
