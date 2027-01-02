//! DA9091 real-time clock and battery policy for the Pi 5.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod battery;
mod calendar;
mod clock;
mod controller;
mod ffi;
mod kpi;
mod mailbox;

#[cfg(test)]
mod tests;

pub use controller::register;
