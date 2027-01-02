//! AIR shader translation for Pectin.

#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(any(
    test,
    native_bc_test,
    native_lower_test,
    native_math_test,
    native_module_test,
    native_reflection_test,
    native_survey_test,
    native_unordered_test,
    native_unroll_test,
    feature = "hosted",
    panic = "unwind"
))]
extern crate std;

// Keep the hosted panic runtime and its thread-local storage out of the ARM64e slice.
#[cfg(all(
    not(test),
    not(native_lower_test),
    not(native_math_test),
    not(native_module_test),
    not(native_reflection_test),
    not(native_survey_test),
    not(native_unordered_test),
    not(native_unroll_test),
    not(native_bc_test),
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
#[cfg(not(test))]
mod bc;
#[cfg(native_bc_test)]
mod bc_reference;
#[cfg(not(test))]
mod llvm;
#[cfg(not(test))]
mod math;
#[cfg(not(test))]
mod metadata;
#[cfg(not(test))]
mod nir;
#[cfg(all(not(test), any(feature = "hosted", native_reflection_test)))]
mod reflect;
#[cfg(not(test))]
mod stitch;
#[cfg(not(test))]
mod storage;
#[cfg(native_survey_test)]
mod survey;
#[cfg(any(not(test), feature = "hosted"))]
mod zstd_stubs;

#[cfg(not(test))]
pub mod compiler {
    //! Direct entry points for the Metal pipeline compiler.
    pub use crate::air2nir::interface::Varyings;
    pub use crate::llvm::ir::specialize::Constants;
    pub use crate::llvm::translate::{Linked, Stage};
    pub use crate::nir::block_texel;
    pub use crate::nir::imageblock::SLICE_FORMATS;
    #[cfg(feature = "compiler-test")]
    pub use crate::nir::imageblock::fixture_image_store;
    pub use crate::nir::interface::Info;
    pub use crate::nir::texture::{TextureInstruction, TextureSource};
    #[cfg(all(feature = "compiler-test", feature = "hosted"))]
    pub use crate::reflect::argument_buffer::check_argument_buffer;
    #[cfg(feature = "compiler-test")]
    pub use crate::stitch::resolve_constants;
}
