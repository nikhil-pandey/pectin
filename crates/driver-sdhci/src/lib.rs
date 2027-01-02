//! BCM2712 SDHCI card protocol, transfers and identification.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod bus;
mod card;
mod command;
#[cfg(native_bootdev_host)]
#[path = "bootdev_host/disk.rs"]
pub mod disk;
mod engine;
mod ffi;
mod identity;
#[cfg(any(test, native_bootdev_host))]
mod pio_fixture;
mod retry;
mod start;
mod transfer;

#[cfg(test)]
mod tests;
