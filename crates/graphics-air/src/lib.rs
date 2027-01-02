//! AIR shader translation for Pectin.

#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(any(test, native_math_test, feature = "hosted", panic = "unwind"))]
extern crate std;

// Keep the hosted panic runtime and its thread-local storage out of the ARM64e slice.
#[cfg(all(
    not(test),
    not(native_math_test),
    not(feature = "hosted"),
    panic = "abort"
))]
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
// The standalone BC recorder needs these modules under cfg(test). Cargo's
// hosted harness has no decoder entry unless the compiler fixtures request it.
#[cfg(any(not(test), not(feature = "hosted"), feature = "compiler-test"))]
mod bc;
#[cfg(all(not(test), feature = "comparison"))]
mod bc_reference;
#[cfg(not(test))]
mod llvm;
#[cfg(not(test))]
mod math;
#[cfg(not(test))]
mod metadata;
#[cfg(any(not(test), not(feature = "hosted"), feature = "compiler-test"))]
mod nir;
#[cfg(not(test))]
mod reflect;
#[cfg(not(test))]
mod stitch;
#[cfg(not(test))]
mod storage;
#[cfg(any(not(test), feature = "hosted"))]
mod zstd_stubs;

#[cfg(not(test))]
pub mod compiler {
    //! Direct entry points for the Metal pipeline compiler.
    pub use crate::air2nir::interface::Varyings;
    pub use crate::llvm::translate::Stage;
    pub use crate::nir::block_texel;
    pub use crate::nir::interface::Info;
}
