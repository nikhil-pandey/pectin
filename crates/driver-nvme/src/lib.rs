//! NVMe commands, queue state, physical page lists and controller reports.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod controller;
mod ffi;
mod host_memory;
mod identify;
mod io;
mod pages;
mod polled;
mod queue;
mod request;
mod smart;
mod trim;

#[cfg(test)]
mod tests;
