//! 26B131 EL1 compatibility, ported from kernel/translation/controller.c,
//! el1_shim.c, float_path.c and unaligned.c. Includes work derived from
//! Cam396's Project Malum.
//! See ACKNOWLEDGMENTS.md and third_party/licenses/cam396.txt.

#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod arithmetic;
#[cfg(target_os = "none")]
mod complex;
mod float;
#[cfg(any(test, target_os = "none"))]
mod irq;
#[cfg(any(test, target_os = "none"))]
mod scalar;
#[cfg(test)]
mod tests;

// Hosted workloads exercise the same value-only decisions without linking
// XNU's entry points, privileged instructions or assembly bindings.
#[cfg(not(target_os = "none"))]
extern crate std;
#[cfg(not(target_os = "none"))]
pub use {
    arithmetic::flags,
    float::{Operands, Vector, registers, x86_operation},
};

#[cfg(target_os = "none")]
mod context;
#[cfg(target_os = "none")]
mod controller;
#[cfg(target_os = "none")]
mod entry;
#[cfg(target_os = "none")]
mod flag_sites;
#[cfg(any(test, target_os = "none"))]
mod gic;
#[cfg(target_os = "none")]
mod hardware;
#[cfg(target_os = "none")]
mod instructions;
#[cfg(target_os = "none")]
mod kept_sites;
#[cfg(any(test, target_os = "none"))]
mod lanes;
#[cfg(target_os = "none")]
mod memory;
#[cfg(all(
    target_os = "none",
    any(qemu_device_memory, qemu_fast_path, qemu_emulation)
))]
mod qemu;
#[cfg(target_os = "none")]
mod shim;
#[cfg(target_os = "none")]
mod unaligned;
#[cfg(target_os = "none")]
mod user_access;
