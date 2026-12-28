//! Startup GPT selection and the EAN journal format from kernel/runtime/nvstore_ean.cpp.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod crc32;
mod ffi;
mod gpt;
mod journal;
