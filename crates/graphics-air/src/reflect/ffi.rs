//! Owned C reflection trees and the two exports in graphics/compiler/air_reflect.h.
#![allow(
    unsafe_code,
    reason = "Metal borrows and adjusts a tree of native arrays until mf_air_reflection_free"
)]

use super::{Error, Reflection, Result, Type, reflect};
use core::cell::Cell;
use core::ffi::{CStr, c_char, c_void};
use core::mem::{align_of, size_of};
use core::ptr::{self, null_mut};
use core::slice;

// SAFETY: The plug-in and the host tests link the C allocator with these signatures.
unsafe extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn free(ptr: *mut c_void);
}

struct Block {
    next: *mut Block,
}

// Each allocation has its own header. No reallocation can invalidate a
// previously published element or string, even when the owner itself moves.
#[derive(Default)]
pub(super) struct Storage(Cell<*mut Block>);

pub(super) struct Allocation<'a, T>(pub(super) &'a mut [T]);

impl Storage {
    pub(super) fn array<T: Copy + Default>(&self, count: usize) -> Result<Allocation<'_, T>> {
        if align_of::<T>() > align_of::<Block>() {
            return Err(Error::Memory);
        }
        let bytes = size_of::<T>()
            .checked_mul(count)
            .and_then(|n| n.checked_add(size_of::<Block>()))
            .filter(|&n| n <= isize::MAX as usize)
            .ok_or(Error::Memory)?;
        // SAFETY: malloc aligns the header, which has the alignment of a pointer.
        let block = unsafe { malloc(bytes).cast::<Block>() };
        if block.is_null() {
            return Err(Error::Memory);
        }
        // SAFETY: The checked allocation holds a header and count aligned items.
        // Only the header is ever accessed through the list. Each returned slice
        // borrows a distinct fresh payload until Storage drops. Copy excludes
        // destructors and every item is initialized before forming the slice.
        unsafe {
            block.write(Block {
                next: self.0.replace(block),
            });
            let items = block.add(1).cast::<T>();
            for i in 0..count {
                items.add(i).write(T::default());
            }
            Ok(Allocation(slice::from_raw_parts_mut(items, count)))
        }
    }

    pub(super) fn string(&self, value: &[u8]) -> Result<*const c_char> {
        let Allocation(bytes) = self.array::<u8>(value.len() + 1)?;
        bytes[..value.len()].copy_from_slice(value);
        Ok(bytes.as_ptr().cast())
    }

    pub(super) fn element(&self, value: Type) -> Result<*const Type> {
        let Allocation(element) = self.array(1)?;
        element[0] = value;
        Ok(element.as_ptr())
    }
}

impl Drop for Storage {
    fn drop(&mut self) {
        let mut block = self.0.get();
        while !block.is_null() {
            // SAFETY: Every node was linked once by array. The owner now has
            // exclusive access and reads the next pointer before releasing it.
            unsafe {
                let next = (*block).next;
                free(block.cast());
                block = next;
            }
        }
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
/// ownership of a non-null result and releases it with mf_air_reflection_free.
// SAFETY: This is the air_reflect.h entry point called from Metal's reflection.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_reflect(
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
/// A non-null pointer must transfer the sole live result of mf_air_reflect.
/// No caller may access it or any of its contents after this call.
// SAFETY: air_reflect.h declares this exact nullable destructor.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_reflection_free(reflection: *mut Reflection) {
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
