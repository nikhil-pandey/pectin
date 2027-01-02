//! Preserve the byte-wise volatile erasure used by keystore_identity.hpp.
#![allow(
    unsafe_code,
    reason = "Safe stores to dead scratch buffers may be elided"
)]

use core::{mem, ptr};

use crate::identity::{BoardKeys, HardwareInputs};
use crate::sha256::Sha256;

/// # Safety
/// The value must contain only plain integers, byte arrays or padding. The
/// all-zero representation must be valid and no field may require destruction.
unsafe fn wipe<T: ?Sized>(value: &mut T) {
    let bytes = ptr::from_mut(value).cast::<u8>();
    for offset in 0..mem::size_of_val(value) {
        // SAFETY: The exclusive borrow covers this byte, including any padding.
        // Volatile stores overwrite bytes without reading their original values.
        unsafe { bytes.add(offset).write_volatile(0) };
    }
}

pub fn bytes(buffer: &mut [u8]) {
    // SAFETY: Every byte admits zero.
    unsafe { wipe(buffer) }
}

pub fn schedule(words: &mut [u32; 64]) {
    // SAFETY: The message schedule is an array of plain integers.
    unsafe { wipe(words) }
}

pub fn state(state: &mut Sha256) {
    // SAFETY: The C-compatible state contains only integers, arrays and padding.
    unsafe { wipe(state) }
}

pub fn initialize_keys(storage: &mut mem::MaybeUninit<BoardKeys>) -> &mut BoardKeys {
    // SAFETY: BoardKeys contains only integer fields, byte arrays and a
    // boolean. The volatile stores initialize every byte without reading
    // the previous contents. All-zero represents unavailable with no serial.
    unsafe {
        wipe(storage);
        storage.assume_init_mut()
    }
}

pub fn inputs(input: &mut HardwareInputs) {
    // SAFETY: Plain boolean, integer and byte fields all admit zero.
    unsafe { wipe(input) }
}

pub fn request(frame: &mut [u32; 16]) {
    for word in frame {
        // SAFETY: The exclusive frame borrow covers each aligned word.
        unsafe { ptr::write_volatile(word, 0) }
    }
}
