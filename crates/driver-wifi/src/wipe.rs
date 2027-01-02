//! Keep station scratch and key erasure observable even at the end of a scope.
#![allow(
    unsafe_code,
    reason = "Volatile stores preserve erasure of dead buffers"
)]

pub fn bytes(value: &mut [u8]) {
    for byte in value {
        // SAFETY: Each byte is exclusively borrowed and admits zero.
        unsafe { core::ptr::write_volatile(byte, 0) }
    }
}

#[cfg(any(test, all(target_os = "none", not(feature = "debug-station"))))]
pub fn words(value: &mut [u32]) {
    for word in value {
        // SAFETY: Each word is aligned, writable and admits zero.
        unsafe { core::ptr::write_volatile(word, 0) }
    }
}
