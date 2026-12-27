//! 26B131 EL1 compatibility, ported from kernel/translation/controller.c,
//! el1_shim.c, float_path.c and unaligned.c. Includes work derived from
//! Cam396's Project Malum.
//! See ACKNOWLEDGMENTS.md and third_party/licenses/cam396.txt.

#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

#[cfg(target_arch = "aarch64")]
mod context;
#[cfg(target_arch = "aarch64")]
mod controller;
#[cfg(target_arch = "aarch64")]
mod entry;
#[cfg(target_arch = "aarch64")]
mod hardware;
#[cfg(target_arch = "aarch64")]
mod instructions;
#[cfg(target_arch = "aarch64")]
mod memory;
#[cfg(target_arch = "aarch64")]
mod shim;
#[cfg(target_arch = "aarch64")]
mod unaligned;
#[cfg(target_arch = "aarch64")]
mod user_access;
