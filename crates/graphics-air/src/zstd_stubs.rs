//! LLVM Support expects these zstd symbols even though AIR has no zstd
//! sections. Preserve the original failure values without touching buffers.
#![cfg_attr(
    any(not(test), not(feature = "hosted")),
    allow(unsafe_code, reason = "Export the eight C names used by static LLVM")
)]
#![cfg_attr(all(test, feature = "hosted"), forbid(unsafe_code))]

#[cfg(all(test, feature = "hosted"))]
mod tests;

use core::ffi::{c_char, c_int, c_uint, c_void};
use core::ptr::null_mut;

static ERROR_NAME: &core::ffi::CStr = c"zstd not available (Metal plug-in build)";
const FAILURE: usize = usize::MAX;

// Keep a single definition per stub. The host workload calls the same bodies
// with the Rust ABI and cannot interpose on the test runner's own LLVM.
// The standalone Apple checker still needs the real static LLVM imports.
macro_rules! zstd_exports {
    ($($name:ident($($arg:tt : $ty:ty),*) -> $result:ty $body:block)*) => {
        $(
            // SAFETY: Signatures match mfcs_zstd_stubs.c at 8b9bac3b. Static LLVM
            // is the only native caller. No buffer is accessed or retained.
            #[cfg(any(not(test), not(feature = "hosted")))]
            #[unsafe(no_mangle)]
            pub extern "C" fn $name($($arg: $ty),*) -> $result $body

            #[cfg(all(test, feature = "hosted"))]
            #[allow(non_snake_case, reason = "Preserve the LLVM interface names")]
            fn $name($($arg: $ty),*) -> $result $body
        )*
    };
}

zstd_exports! {
    ZSTD_createCCtx() -> *mut c_void { null_mut() }
    ZSTD_freeCCtx(_: *mut c_void) -> usize { 0 }
    ZSTD_CCtx_setParameter(_: *mut c_void, _: c_int, _: c_int) -> usize { FAILURE }
    ZSTD_compressBound(size: usize) -> usize {
        size.wrapping_add(size >> 8).wrapping_add(64)
    }
    ZSTD_compress2(_: *mut c_void, _: *mut c_void, _: usize, _: *const c_void, _: usize) -> usize {
        FAILURE
    }
    ZSTD_decompress(_: *mut c_void, _: usize, _: *const c_void, _: usize) -> usize { FAILURE }
    ZSTD_isError(code: usize) -> c_uint { c_uint::from(code > 0usize.wrapping_sub(120)) }
    ZSTD_getErrorName(_: usize) -> *const c_char {
        ERROR_NAME.as_ptr()
    }
}
