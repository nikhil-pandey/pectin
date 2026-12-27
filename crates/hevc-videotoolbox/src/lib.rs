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

mod engine;
mod engine_client;
mod ffi;
mod framework;
#[cfg(not(test))]
mod hook;
mod kept;
mod kern_ffi;
mod kern_v3d;
#[cfg(not(test))]
mod provider;
#[cfg(not(test))]
mod provider_ffi;
mod sample_abi;
mod software;
mod threads;

// The Metal bundle includes the video provider only in its ARM slices.
#[cfg(target_arch = "aarch64")]
mod neon;
#[cfg(target_arch = "aarch64")]
mod sand;
#[cfg(target_arch = "aarch64")]
mod sand_ffi;
