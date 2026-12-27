//! BCM2712 HEVC buffer layout, CPU register writes and FIFO validation.

#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

// A hosted commands archive uses std for its panic runtime. The kernel
// has no runtime. None of the command paths should retain a panic call in release.
#[cfg(not(target_os = "none"))]
extern crate std;

mod abi;
mod check;
mod ffi;
mod layout;
mod regs;
