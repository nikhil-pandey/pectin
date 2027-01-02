//! BCM2712 VideoCore property transport shared by the mailbox and RTC drivers.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod channel;
mod transport;

pub use channel::{Channel, Mailbox, Reply, Sender};

#[cfg(all(feature = "simulation", not(target_os = "none")))]
pub use channel::simulation::Simulated;
