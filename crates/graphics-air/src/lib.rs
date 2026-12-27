//! AIR shader translation for Pectin.

#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(any(test, panic = "unwind"))]
extern crate std;

// Keep the hosted panic runtime and its thread-local storage out of the ARM64e slice.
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

#[cfg(not(test))]
mod air2nir;
mod bc;
#[cfg(not(test))]
mod llvm;
#[cfg(not(test))]
mod math;
#[cfg(not(test))]
mod metadata;
mod nir;
#[cfg(not(test))]
mod reflect;
#[cfg(not(test))]
mod stitch;
#[cfg(not(test))]
mod storage;
