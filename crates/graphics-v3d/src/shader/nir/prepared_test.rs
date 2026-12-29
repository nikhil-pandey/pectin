//! Private pass and cache entry points for tests/graphics/test_prepared.c.
#![allow(
    unsafe_code,
    reason = "the Mesa workload lends live NIR roots and directory entries"
)]

use super::Nir;
use crate::abi::Device;
use crate::shader::{cache, mesa::Compiler};
use core::ffi::{CStr, c_char, c_void};
use core::mem::ManuallyDrop;
use core::ptr::null_mut;

macro_rules! prepare {
    ($name:ident, $method:ident) => {
        /// # Safety
        /// Lend one initialized, exclusive NIR of the matching stage.
        // SAFETY: Unique private test interface declared in test_prepared.c.
        #[unsafe(no_mangle)]
        unsafe extern "C" fn $name(raw: *mut c_void) {
            // SAFETY: Only borrow this live root. Its caller retains ownership.
            if let Some(shader) = unsafe { Nir::take(raw) } {
                ManuallyDrop::new(shader).$method();
            }
        }
    };
}

prepare!(pectin_prepare_render, render);
prepare!(pectin_prepare_kernel, optimize);

/// # Safety
/// Lend one live device and a mutable shader. prepare runs synchronously
/// and must leave the same shader root live.
// SAFETY: Private test entry point for the original test_prepared.c workload.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_prepare_stored(
    dev: *mut Device,
    shader: *mut c_void,
    prepare: unsafe extern "C" fn(*mut c_void),
) {
    // SAFETY: The callback sees the original borrowed root. ManuallyDrop
    // keeps ownership with the caller on both a hit and a miss.
    unsafe {
        if let Some(s) = Nir::take(shader) {
            ManuallyDrop::new(s).stored(&Compiler::new(dev, null_mut()), |s| prepare(s.raw()));
        }
    }
}

/// # Safety
/// Supply a live NUL-terminated directory entry name.
// SAFETY: Private predicate for the original cache-corruption workload.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_shader_is_entry(name: *const c_char) -> bool {
    // SAFETY: The directory iterator lends its terminated name for this call.
    cache::is_entry(unsafe { CStr::from_ptr(name) }.to_bytes())
}
