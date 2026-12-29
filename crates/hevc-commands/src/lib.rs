//! BCM2712 HEVC buffer layout, CPU register writes and FIFO validation.

#![no_std]
#![deny(unsafe_code)]
#![cfg_attr(feature = "library", forbid(unsafe_code))]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

// Hosted tests use std. The kernel and the Metal plug-in provide their own panic handlers.
#[cfg(all(
    not(target_os = "none"),
    any(not(feature = "library"), test, panic = "unwind")
))]
extern crate std;

mod abi;
mod layout;
#[cfg(feature = "library")]
pub use {
    abi::{Sizes, Status},
    layout::sizes,
};

#[cfg(not(feature = "library"))]
mod check;
#[cfg(not(feature = "library"))]
mod ffi;
#[cfg(not(feature = "library"))]
mod regs;
