//! Freestanding BSD root discovery, add-on scanout and process identity policy.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

// XNU enters Apple USB directly. Keep it in this archive so early PCI
// matching and startup share one RP1 endpoint and interrupt controller.
#[cfg(target_os = "none")]
use pectin_driver_usb as _;

#[cfg(target_os = "none")]
mod addon;
#[cfg(target_os = "none")]
mod discovery;
#[cfg(target_os = "none")]
mod ffi;
#[cfg(target_os = "none")]
mod services;
#[cfg(any(target_os = "none", test))]
mod startup;
#[cfg(any(target_os = "none", test))]
mod vmm_identity;

#[cfg(test)]
mod tests;
