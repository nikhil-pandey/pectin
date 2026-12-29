//! Standalone HEVC command entry points for host C comparisons.

#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

extern crate std;

mod ffi;

pub use pectin_hevc_layout::{Sizes, Status, sizes};
