//! BCM2712 HEVC buffer layout, CPU register writes and FIFO validation.

#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

// The standalone kernel archive traps on panic. Host callers link std.
#[cfg(not(target_os = "none"))]
extern crate std;

mod abi;
mod check;
mod ffi;
mod regs;

pub use pectin_hevc_layout::{Sizes, Status, sizes};
