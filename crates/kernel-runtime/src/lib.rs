//! Freestanding BSD root discovery, add-on scanout and process identity policy.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod ffi;
mod startup;
mod vmm_identity;

#[cfg(test)]
mod tests;
