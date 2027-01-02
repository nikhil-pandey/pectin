//! Temporary AIR operands, phi destinations and C-owned, address-stable reflection trees.
#![allow(
    unsafe_code,
    reason = "AIR reflection storage is released by the plug-in's C allocator"
)]

use core::cell::Cell;
use core::ffi::{c_char, c_void};
use core::fmt::{self, Write};
use core::mem::{MaybeUninit, align_of, size_of};
use core::slice;

pub(super) struct OutOfMemory;

// SAFETY: The plug-in and the host tests link the C allocator with these signatures.
unsafe extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn free(ptr: *mut c_void);
    #[cfg(not(test))]
    safe fn abort() -> !;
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
    pub(super) fn array<T: Copy + Default>(
        &self,
        count: usize,
    ) -> Result<Allocation<'_, T>, OutOfMemory> {
        if align_of::<T>() > align_of::<Block>() {
            return Err(OutOfMemory);
        }
        let bytes = size_of::<T>()
            .checked_mul(count)
            .and_then(|n| n.checked_add(size_of::<Block>()))
            .filter(|&n| n <= isize::MAX as usize)
            .ok_or(OutOfMemory)?;
        // SAFETY: malloc aligns the header, which has the alignment of a pointer.
        let block = unsafe { malloc(bytes).cast::<Block>() };
        if block.is_null() {
            return Err(OutOfMemory);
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

    // The translator cannot continue with a partial phi list. Preserve
    // the native arena's fatal allocation failure for these records only.
    #[cfg(not(test))]
    pub(super) fn phi_slots<T: Copy>(&self, count: usize) -> Allocation<'_, Option<T>> {
        self.array(count).unwrap_or_else(|_| abort())
    }

    #[cfg(any(
        all(test, not(feature = "comparison")),
        feature = "hosted",
        native_reflection_test
    ))]
    pub(super) fn string(&self, value: &[u8]) -> Result<*const c_char, OutOfMemory> {
        let Allocation(bytes) = self.array::<u8>(value.len() + 1)?;
        bytes[..value.len()].copy_from_slice(value);
        Ok(bytes.as_ptr().cast())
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

// Match snprintf's byte truncation, including non-UTF-8 AIR names. The caller
// can supply an uninitialized buffer and only the message and NUL are written.
#[derive(Default)]
pub(crate) struct Diagnostic<'a>(&'a mut [MaybeUninit<u8>]);

impl Diagnostic<'_> {
    pub(crate) fn push(&mut self, bytes: &[u8]) {
        if !self.0.is_empty() {
            let count = bytes.len().min(self.0.len() - 1);
            let (prefix, rest) = core::mem::take(&mut self.0).split_at_mut(count);
            prefix.write_copy_of_slice(&bytes[..count]);
            rest[0].write(0);
            self.0 = rest;
        }
    }
}

impl Write for Diagnostic<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.push(text.as_bytes());
        Ok(())
    }
}

/// # Safety
/// A non-null error buffer must be exclusively writable for size bytes
/// throughout the returned borrow, in one live allocation.
pub(crate) unsafe fn diagnostic<'a>(err: *mut c_char, size: usize) -> Diagnostic<'a> {
    let mut output = if err.is_null() || size > isize::MAX as usize {
        Diagnostic(&mut [])
    } else {
        // SAFETY: The caller lends this many possibly uninitialized bytes.
        Diagnostic(unsafe { slice::from_raw_parts_mut(err.cast(), size) })
    };
    output.push(b"");
    output
}
