//! Compressed sample replay, the V3D decoder client and VideoToolbox pixel buffers.

#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(any(test, panic = "unwind"))]
extern crate std;

#[cfg(all(not(test), panic = "abort"))]
#[panic_handler]
#[allow(
    unsafe_code,
    reason = "Use libSystem without thread-local panic state in ARM64e"
)]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: C's abort(void) takes no arguments and never returns.
    unsafe extern "C" {
        safe fn abort() -> !;
    }
    abort()
}

// The Intel Metal slice omits HEVC. Engine and replay tests run on either host.
#[cfg(any(test, target_arch = "aarch64"))]
mod engine;
#[cfg(any(test, target_arch = "aarch64"))]
mod engine_client;
#[cfg(any(test, target_arch = "aarch64"))]
mod ffi;
#[cfg(all(not(test), target_arch = "aarch64"))]
mod framework;
#[cfg(all(not(test), target_arch = "aarch64"))]
mod hook;
#[cfg(any(test, target_arch = "aarch64"))]
mod kept;
#[cfg(any(test, target_arch = "aarch64"))]
mod kern_ffi;
#[cfg(any(test, target_arch = "aarch64"))]
mod kern_v3d;
#[cfg(all(not(test), target_arch = "aarch64"))]
mod platform;
#[cfg(test)]
#[path = "engine/tests/iokit.rs"]
mod platform;
#[cfg(all(not(test), target_arch = "aarch64"))]
mod provider;
#[cfg(all(not(test), target_arch = "aarch64"))]
mod provider_ffi;
#[cfg(any(test, target_arch = "aarch64"))]
mod sample_abi;
#[cfg(all(not(test), target_arch = "aarch64"))]
mod software;
#[cfg(any(test, target_arch = "aarch64"))]
mod threads;

#[cfg(all(not(test), target_arch = "aarch64"))]
use ffi::software_ffi as software_session;

#[cfg(all(not(test), target_arch = "aarch64"))]
mod neon;
#[cfg(all(not(test), target_arch = "aarch64"))]
mod sand;
#[cfg(all(not(test), target_arch = "aarch64"))]
mod sand_ffi;
