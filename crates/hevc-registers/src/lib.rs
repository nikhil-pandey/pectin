//! BCM2712 HEVC FIFO validation and register plans for both decoder phases.

#![no_std]
#![forbid(unsafe_code)]

mod abi;
mod check;
mod regs;

pub use abi::{MAX_REFS, PHASE1_WRITES, PHASE2_WRITES, Picture, Write};
pub use check::check_fifo;
pub use regs::registers;
