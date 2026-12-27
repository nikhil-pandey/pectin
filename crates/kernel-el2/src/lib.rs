//! Resident EL2 services for the 26B131 guest. Ported from kernel/shim/el2.c,
//! adapted from Cam396's Project Malum. See ACKNOWLEDGMENTS.md.

#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod firmware;

// The host exercises the same PSCI and diagnostic decisions via tests/cpu/platform.c.
#[cfg(not(target_os = "none"))]
extern crate std;
#[cfg(not(target_os = "none"))]
mod host;

#[cfg(target_os = "none")]
mod entry;
#[cfg(target_os = "none")]
mod hardware;
#[cfg(target_os = "none")]
mod observer;
#[cfg(target_os = "none")]
mod resident;
