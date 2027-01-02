//! BCM2712 HEVC decoder discovery, address planning and job admission.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod address;
#[cfg(target_arch = "aarch64")]
mod bus;
mod engine;
mod ffi;
mod identity;
mod interrupt;
mod probe;
mod session;
mod submission;

pub use identity::check as check_identity;
pub use probe::observe;
