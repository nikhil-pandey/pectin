//! Portable HEVC decoder logic.

#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

// Host tools that unwind and the Rust test harness supply their own panic runtime.
#[cfg(any(test, panic = "unwind"))]
extern crate std;

// The Metal plug-in cannot use thread-local storage in its ARM64e slice.
// Keep the native abort boundary independent of Rust's hosted panic runtime.
#[cfg(all(not(test), not(feature = "library"), panic = "abort"))]
#[panic_handler]
#[allow(
    unsafe_code,
    reason = "libSystem supplies abort for the native plug-in"
)]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: C's abort(void) takes no arguments and never returns.
    unsafe extern "C" {
        safe fn abort() -> !;
    }
    abort()
}

mod decoder;
#[cfg(not(feature = "library"))]
mod decoder_ffi;
mod emit;
#[cfg(not(feature = "library"))]
mod ffi;
mod pace;
mod params;
mod slice;
mod types;

// The engine must snapshot the DPB on a leading picture and update slot counts
// after creating the hardware session. Keep the C adapters private.
#[cfg(feature = "library")]
pub use {
    decoder::starts_picture,
    emit::Fifo,
    pace::Pace,
    types::{Decoder, Picture, Slice, Sps, Status},
};
