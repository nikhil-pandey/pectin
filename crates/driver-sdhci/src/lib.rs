//! BCM2712 SDHCI card protocol, transfers, partition recovery and identification.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod bus;
mod card;
mod card_layout;
mod command;
mod ffi;
mod identity;
mod transfer;

#[cfg(test)]
mod tests;
