//! RP1 PL011 line settings, software flow control and IOSerialFamily queues.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod layout;
pub mod line;
pub mod port;
pub mod pump;
pub mod queue;

#[cfg(target_os = "none")]
mod service;
#[cfg(target_os = "none")]
pub use service::publish;

#[cfg(test)]
mod tests;
