//! Shared PCIe windows, RP1 discovery and interrupt routing.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

use pectin_platform_pcie as pcie;

#[cfg(test)]
mod boot;
mod console;
#[cfg(target_os = "none")]
mod controller;
#[cfg_attr(
    not(target_os = "none"),
    allow(dead_code, reason = "Only the driver configures PCIe2 and MSI-X")
)]
mod endpoint;
mod ffi;
mod firmware;
#[cfg_attr(
    not(target_os = "none"),
    allow(dead_code, reason = "Only the driver configures PCIe2 and MSI-X")
)]
mod msi;
#[cfg(target_os = "none")]
mod service;

#[cfg(target_os = "none")]
pub use controller::{acknowledge, acquire_base, prepare, route};
pub use ffi::{Header, Target, discover_header, usb_interrupts};
pub use firmware::header::{I2C_PINS, SPI_PINS, uart_pins};
pub use firmware::{BoardSettings, board_settings, eth_interrupt, pcie1_msi};
#[cfg(target_os = "none")]
pub use service::{base, initialize, provider};
