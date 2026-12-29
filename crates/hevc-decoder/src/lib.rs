//! Standalone HEVC decoder and pacing entry points for native comparisons.

#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

// Host tools that unwind and the Rust test harness supply their own panic runtime.
#[cfg(any(test, panic = "unwind"))]
extern crate std;

// The Metal plug-in cannot use thread-local storage in its ARM64e slice.
// Keep the native abort boundary independent of Rust's hosted panic runtime.
#[cfg(all(not(test), panic = "abort"))]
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

mod decoder_ffi;
mod ffi;

pub use pectin_hevc_bitstream::{Decoder, Fifo, Pace, Picture, Slice, Sps, Status, starts_picture};
