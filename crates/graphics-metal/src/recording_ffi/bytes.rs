//! Fragment configuration and setBytes: storage. The device owns the slots and frees them
//! after the last draw or dispatch. The caller's bytes never escape a setter.

use super::inline::InlineData;
use super::{free, malloc, realloc};
use crate::encoder::{self, InlineCopy};
use crate::recording::{Buffer, render};
use core::mem::{MaybeUninit, offset_of};
use core::ptr;

/// # Safety
/// Lend a separate draw-state array and readable inline bytes or a live
/// buffer mapping of the stated length. The selected bytes need only stay
/// accessible during this call.
// SAFETY: recording.h checks the output size and the slot layout.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_fragment_config(
    output: &mut [MaybeUninit<u8>; 64],
    binding: Option<&Buffer>,
    bytes: *const u8,
    length: usize,
) -> u8 {
    let Some((source, count)) = render::fragment_config(binding, bytes, length) else {
        return 0;
    };
    // SAFETY: The selected prefix is at most 49 bytes from a disjoint
    // source. A raw copy preserves padding and leaves the suffix untouched.
    unsafe { ptr::copy_nonoverlapping(source, output.as_mut_ptr().cast(), count) };
    count as u8
}

#[repr(C)]
struct Storage<'a> {
    bytes: &'a mut *mut u8,
    capacity: &'a mut usize,
}

const _: () = {
    assert!(size_of::<Storage>() == 16 && align_of::<Storage>() == 8);
    assert!(offset_of!(Storage, bytes) == 0 && offset_of!(Storage, capacity) == 8);
};

enum Growth {
    Resize,
    Replace,
}

impl Storage<'_> {
    /// # Safety
    /// The pair must start null and zero or describe this encoder's exclusive
    /// libSystem allocation. Supply a disjoint source for the requested copy.
    unsafe fn store(&mut self, source: *const u8, length: usize, growth: Growth) -> bool {
        if source.is_null() || length == 0 {
            return false;
        }
        if length > *self.capacity {
            let old = (*self.bytes).cast();
            // SAFETY: Only this slot owns old. Either allocation path leaves
            // it live on failure. Compute replaces it only after malloc succeeds.
            let bytes = unsafe {
                match growth {
                    Growth::Resize => realloc(old, length),
                    Growth::Replace => malloc(length),
                }
            };
            if bytes.is_null() {
                return false;
            }
            if matches!(growth, Growth::Replace) && !old.is_null() {
                // SAFETY: malloc left the old allocation live and disjoint.
                unsafe { free(old) };
            }
            *self.bytes = bytes.cast();
            *self.capacity = length;
        }
        // SAFETY: The allocation now holds at least length bytes, separate
        // from the source. The raw copy preserves uninitialized padding.
        unsafe { ptr::copy_nonoverlapping(source, *self.bytes, length) };
        true
    }
}

/// # Safety
/// The slot must belong to a live encoder. Read at most the active length
/// and finish before the next update or teardown.
// SAFETY: native/encoder.h checks the ivar layout on both architectures.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_inline_bytes(slot: &InlineData) -> *const u8 {
    match slot.length {
        0 => ptr::null(),
        length if length <= slot.local.len() => slot.local.as_ptr().cast(),
        _ => slot.large,
    }
}

/// # Safety
/// Lend one exclusive WindowServer slot, initially zeroed or populated by
/// this setter. The source must be disjoint and readable for length bytes.
/// Keep the allocation until reuse or teardown.
// SAFETY: native/encoder.h checks the slot layout and local array's exact size.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_inline_copy(slot: &mut InlineData, source: *const u8, length: usize) {
    slot.length = 0;
    if source.is_null() {
        return;
    }
    match encoder::inline_copy(length, slot.local.len()) {
        InlineCopy::Empty => return,
        InlineCopy::Local => {
            // SAFETY: The length fits this disjoint local array.
            unsafe { ptr::copy_nonoverlapping(source, slot.local.as_mut_ptr().cast(), length) };
        }
        InlineCopy::Large => {
            let mut storage = Storage {
                bytes: &mut slot.large,
                capacity: &mut slot.capacity,
            };
            // SAFETY: The slot retains its private allocation even for local copies.
            if !unsafe { storage.store(source, length, Growth::Resize) } {
                return;
            }
        }
    }
    slot.length = length;
}

/// # Safety
/// Lend one exclusive compute allocation, initially empty, with its length
/// and optional separate built-in slot and length. Supply a disjoint source
/// for both copies. Release the old bound object only after a true result.
// SAFETY: The checked compute slot owns all storage supplied to this setter.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_compute_bytes(
    mut storage: Storage<'_>,
    active: &mut usize,
    local: Option<&mut [MaybeUninit<u8>; 256]>,
    local_length: Option<&mut usize>,
    source: *const u8,
    length: usize,
    window_server: bool,
) -> bool {
    if source.is_null() {
        return false;
    }
    // A zero-length update clears the built-in copy only. Even a failed
    // AIR allocation leaves the built-in update visible.
    if let (Some(local), Some(count)) = (local, local_length)
        && length <= local.len()
    {
        // SAFETY: The disjoint built-in slot has room for the entire copy.
        unsafe { ptr::copy_nonoverlapping(source, local.as_mut_ptr().cast(), length) };
        *count = length;
    }
    // SAFETY: The AIR allocation is distinct from the built-in slot.
    if !unsafe { storage.store(source, length, Growth::Replace) } {
        return false;
    }
    *active = length;
    !window_server
}

/// # Safety
/// Supply a live copy owned by the encoder or lend the application render
/// slot's exclusive allocation for replacement from a disjoint source.
/// Keep the bound bytes valid through upload and free the final allocation.
// SAFETY: The native/encoder.h adapter supplies storage only for render setters.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_inline_buffer(
    source: *const u8,
    length: usize,
    storage: Option<&mut Storage<'_>>,
) -> Buffer {
    let Some(storage) = storage else {
        return Buffer::inline(source.cast(), length);
    };
    // SAFETY: Only the application encoder mutates the selected allocation.
    if unsafe { storage.store(source, length, Growth::Resize) } {
        Buffer::inline((*storage.bytes).cast(), length)
    } else {
        Buffer::default()
    }
}
