//! Counter storage is shared by explicit visibility requests and draw
//! encoding. The compiler lock protects each pass and the V3D device.

use crate::pass::{self, COUNTER_BYTES, COUNTERS, MAX_COUNTERS};
use core::ffi::{c_int, c_void};
use core::mem::offset_of;
use core::ptr;
use pectin_graphics_layout::transfer::Buffer;
use pectin_graphics_v3d::compiler as v3d;

#[repr(C)]
pub(super) struct Storage {
    device: *mut c_void,
    modes: *mut *mut u8,
    buffers: *mut [*mut Buffer; MAX_COUNTERS / COUNTERS],
    selected: *mut *mut Buffer,
    at: *mut u32,
    calloc: unsafe extern "C" fn(usize, usize) -> *mut c_void,
    error: *mut u8,
    error_size: usize,
    enabled: bool,
}

const _: () = {
    assert!(MAX_COUNTERS == 32768 && COUNTERS == 1024 && COUNTER_BYTES == 65536);
    assert!(size_of::<Storage>() == 72 && align_of::<Storage>() == 8);
    assert!(offset_of!(Storage, device) == 0 && offset_of!(Storage, modes) == 8);
    assert!(offset_of!(Storage, buffers) == 16 && offset_of!(Storage, selected) == 24);
    assert!(offset_of!(Storage, at) == 32 && offset_of!(Storage, calloc) == 40);
    assert!(offset_of!(Storage, error) == 48 && offset_of!(Storage, error_size) == 56);
    assert!(offset_of!(Storage, enabled) == 64);
};

impl Storage {
    fn fail(&self, message: core::fmt::Arguments<'_>) -> bool {
        if self.error_size != 0 {
            let text = pass::error(message).text;
            let len = text.iter().position(|&b| b == 0).unwrap_or(text.len());
            let count = len.min(self.error_size - 1);
            // SAFETY: The caller lends error_size bytes separate from the
            // pass. Match snprintf's limit without touching the suffix.
            unsafe {
                ptr::copy_nonoverlapping(text.as_ptr(), self.error, count);
                self.error.add(count).write(0);
            }
        }
        false
    }

    /// # Safety
    /// Lend a live device and disjoint pass slots under the compiler lock.
    /// For draws lend both output fields. The pass owns all allocations
    /// through its final submission, including those without a mapping.
    pub(super) unsafe fn select(&self, offset: u32, size: usize, mode: Option<bool>) -> bool {
        if mode.is_none() {
            // SAFETY: The draw starts with no selected buffer on failure.
            unsafe { self.selected.write(ptr::null_mut()) };
        }
        let Some(counter) = pass::counter(offset, size).filter(|_| self.enabled) else {
            return self.fail(format_args!(
                "visibility result at offset {offset}: no 8 bytes for it in the pass's result buffer"
            ));
        };
        // SAFETY: The mode table contains one zeroed byte per result.
        let modes = unsafe {
            if (*self.modes).is_null() {
                *self.modes = (self.calloc)(MAX_COUNTERS, 1).cast();
            }
            *self.modes
        };
        let index = counter.buffer as usize;
        // SAFETY: The validated slot is within the locked pass table.
        // Retain even an unmapped allocation for pass cleanup. Initialize
        // only fresh, mapped storage before the first GPU use.
        let bo = unsafe {
            let mut bo = (*self.buffers)[index];
            if !modes.is_null() && bo.is_null() {
                bo = v3d::create_buffer(self.device, COUNTER_BYTES as u32, c"mfrp_counters", true)
                    .cast();
                (*self.buffers)[index] = bo;
                if !bo.is_null() && !(*bo).map.is_null() {
                    (*bo).map.cast::<u8>().write_bytes(0, COUNTER_BYTES);
                }
            }
            bo
        };
        // SAFETY: Non-null entries remain allocated through pass release.
        if modes.is_null() || bo.is_null() || unsafe { (*bo).map.is_null() } {
            return self.fail(format_args!("out of GPU memory for visibility results"));
        }
        if let Some(boolean) = mode {
            // SAFETY: Validation proved this aligned result has an in-range slot.
            unsafe { *modes.add(offset as usize / 8) = pass::visibility_mode(boolean) };
        } else {
            // SAFETY: A draw provides both output fields, disjoint from the pass.
            unsafe {
                self.at.write(counter.offset);
                self.selected.write(bo);
            }
        }
        true
    }
}

/// # Safety
/// The caller supplies the live, locked pass storage and the current size
/// of its result buffer. The output error span is writable when nonempty.
// SAFETY: Unique implementation of the explicit counter request in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_select_counter(
    storage: &Storage,
    offset: u32,
    size: usize,
    boolean: c_int,
) -> bool {
    // SAFETY: No draw outputs are required by an explicit mode selection.
    unsafe { storage.select(offset, size, Some(boolean != 0)) }
}
