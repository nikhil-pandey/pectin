//! LLVM Support expects these zstd symbols even though AIR has no zstd
//! sections. Preserve the original failure values without touching buffers.
#![allow(unsafe_code, reason = "Export the eight C names used by static LLVM")]

use core::ffi::{c_char, c_int, c_uint, c_void};
use core::ptr::null_mut;

const FAILURE: usize = usize::MAX;

// SAFETY: These declarations match graphics/compiler/mfcs_zstd_stubs.c.
// The native link replaces that object with this archive. None of the
// caller's pointers are dereferenced, freed or retained.
macro_rules! zstd_exports {
    ($($name:ident($($arg:tt : $ty:ty),*) -> $result:ty $body:block)*) => {
        $(
            #[unsafe(no_mangle)]
            pub extern "C" fn $name($($arg: $ty),*) -> $result $body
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
        c"zstd not available (Metal plug-in build)".as_ptr()
    }
}
