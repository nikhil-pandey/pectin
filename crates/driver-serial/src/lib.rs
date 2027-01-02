//! RP1 PL011 line settings, software flow control and IOSerialFamily queues.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod ffi;
mod line;
mod port;
mod pump;
mod queue;

#[cfg(test)]
mod tests;
