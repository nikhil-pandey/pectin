//! Board-bound identity, startup GPT selection and the EAN journal format.
#![no_std]
#![cfg_attr(native_nvstore_host, no_main)]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod board;
mod crc32;
mod erase;
mod ffi;
mod gpt;
mod identity;
mod journal;
mod sha256;

#[cfg(native_nvstore_host)]
mod nvstore_host;

pub use ffi::identity::init;
pub use ffi::store::{initialize_store, persistent, verify_root, write};
pub use identity::BoardKeys;
