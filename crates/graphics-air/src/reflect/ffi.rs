//! Owned C reflection trees and the two exports in graphics/compiler/air_reflect.h.
#![allow(
    unsafe_code,
    reason = "The reflection tree uses the native C allocator and its comparison ABI"
)]

use super::{Reflection, Result, Type, reflect};
use crate::storage::{Allocation, Storage};
use core::ffi::{CStr, c_char, c_void};
use core::mem::size_of;
use core::ptr::{self, null_mut};
use core::slice;

// SAFETY: The plug-in and the host tests link the C allocator with these signatures.
unsafe extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn free(ptr: *mut c_void);
}

impl Storage {
    pub(super) fn element(&self, value: Type) -> Result<*const Type> {
        let Allocation(element) = self.array(1)?;
        element[0] = value;
        Ok(element.as_ptr())
    }
}

#[repr(C)]
struct Owner {
    reflection: Reflection,
    storage: Storage,
}

/// # Safety
/// For this call the caller lends size initialized bitcode bytes, a nullable
/// NUL-terminated function name, and a separate writable err_size byte buffer.
/// Each nonempty region must be one live allocation. The caller takes sole
/// ownership of a non-null result and releases it with free_tree.
pub(super) unsafe fn read_tree(
    bitcode: *const c_void,
    size: usize,
    function: *const c_char,
    err: *mut c_char,
    err_size: usize,
) -> *mut Reflection {
    let bytes = if size == 0 {
        &[]
    } else if bitcode.is_null() || size > isize::MAX as usize {
        return null_mut();
    } else {
        // SAFETY: The caller keeps this checked contiguous region readable.
        unsafe { slice::from_raw_parts(bitcode.cast::<u8>(), size) }
    };
    let name = if function.is_null() {
        None
    } else {
        // SAFETY: The caller keeps this C string live and unchanged for the call.
        Some(unsafe { CStr::from_ptr(function) }.to_bytes())
    };
    let storage = Storage::default();
    match reflect(bytes, name, &storage) {
        Ok(reflection) => {
            // SAFETY: malloc supplies the size and alignment of this C header.
            let owner = unsafe { malloc(size_of::<Owner>()).cast::<Owner>() };
            if !owner.is_null() {
                // SAFETY: The unique allocation receives the initialized header
                // and sole ownership of all backing blocks. Reflection is first.
                unsafe {
                    owner.write(Owner {
                        reflection,
                        storage,
                    })
                };
            }
            owner.cast()
        }
        Err(error) => {
            if !err.is_null() && err_size != 0 {
                let message = error.message();
                let count = message.len().min(err_size - 1);
                // SAFETY: The caller provides room for these bytes and their
                // terminator. The source is disjoint static storage.
                unsafe {
                    ptr::copy_nonoverlapping(message.as_ptr().cast(), err, count);
                    err.add(count).write(0);
                }
            }
            null_mut()
        }
    }
}

/// # Safety
/// A non-null pointer must transfer the sole live result of read_tree.
/// No caller may access it or any of its contents after this call.
pub(super) unsafe fn free_tree(reflection: *mut Reflection) {
    if !reflection.is_null() {
        let owner = reflection.cast::<Owner>();
        // SAFETY: The first field of the repr(C) owner has the allocation's
        // address. Drop releases the backing list before freeing the header.
        unsafe {
            owner.drop_in_place();
            free(owner.cast());
        }
    }
}

// Standalone AIR and the retained compiler fixtures inspect the native tree.
// The renderer consumes the same Rust owner directly.
#[cfg(any(
    not(feature = "hosted"),
    feature = "compiler-test",
    feature = "comparison"
))]
mod comparison {
    use super::*;

    /// # Safety
    /// Lend readable bitcode, an optional terminated name and a disjoint
    /// error buffer as for read_tree. Release the result exactly once.
    // SAFETY: air_reflect.h declares this nullable constructor.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mf_air_reflect(
        bitcode: *const c_void,
        size: usize,
        function: *const c_char,
        err: *mut c_char,
        err_size: usize,
    ) -> *mut Reflection {
        // SAFETY: The comparison interface forwards the same borrowed regions.
        unsafe { read_tree(bitcode, size, function, err, err_size) }
    }

    /// # Safety
    /// Transfer the sole live result of mf_air_reflect, or null.
    // SAFETY: air_reflect.h declares this nullable destructor.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mf_air_reflection_free(reflection: *mut Reflection) {
        // SAFETY: No aliases to the tree may be used after this call.
        unsafe { free_tree(reflection) };
    }
}
