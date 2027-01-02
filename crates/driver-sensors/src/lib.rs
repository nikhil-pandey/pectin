//! Freestanding sensor policies for the Pectin kernel drivers.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod cooling;
mod fan;
mod fan_driver;
mod ffi;
mod smc;
mod smc_requests;
mod smc_service;

pub use cooling::discover as discover_cooling;
pub use fan::Config as FanConfig;
pub use fan_driver::start_fan;
pub use smc_service::start_smc;
