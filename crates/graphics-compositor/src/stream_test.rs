//! Build the command stream with its platform locks in a private process.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

extern crate std;

mod locks;
mod stream;
mod stream_ffi;
