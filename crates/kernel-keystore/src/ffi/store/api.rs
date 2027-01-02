//! Non-virtual AppleNVMeEAN entry points. The kernel redirects the
//! eight methods directly here. Rust callers use the functions in store.
use super::{BAD_ARGUMENT, Object, info, read, session, swap, sys, write};
use core::ptr;

// SAFETY: NVSTORE_REDIRECTS supplies the AppleNVMeEAN receiver and a 32-bit key.
#[unsafe(no_mangle)]
extern "C" fn pectin_nv_ean_get_size(_: Object, key: u32) -> u32 {
    info(key, false)
}

// SAFETY: Same receiver and key types as the size query.
#[unsafe(no_mangle)]
extern "C" fn pectin_nv_ean_get_update_count(_: Object, key: u32) -> u32 {
    info(key, true)
}

// SAFETY: The native caller lends a writable buffer of length bytes.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_nv_ean_read(_: Object, key: u32, data: *mut u8, length: u32) -> u32 {
    // SAFETY: The direct path rejects null before waiting for the store.
    unsafe { read(key, data, length) }
}

// SAFETY: The native caller lends a live descriptor through synchronous completion.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_nv_ean_read_md(_: Object, key: u32, md: Object, length: u32) -> u32 {
    // SAFETY: Validate the descriptor before entering the store, as in XNU.
    unsafe {
        if md.is_null() || sys::length(md) < u64::from(length) {
            return BAD_ARGUMENT;
        }
        super::read_into(key, ptr::null_mut(), md, length)
    }
}

// SAFETY: The native caller lends length readable bytes.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_nv_ean_write(_: Object, key: u32, data: *const u8, length: u32) -> u32 {
    // SAFETY: The journal borrows the source only for the synchronous copy.
    unsafe { write(key, data, length) }
}

// SAFETY: The native caller retains the descriptor until return.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_nv_ean_write_md(_: Object, key: u32, md: Object, length: u32) -> u32 {
    // SAFETY: Check the declared length before allowing a descriptor read.
    unsafe {
        if md.is_null() || sys::length(md) < u64::from(length) {
            return BAD_ARGUMENT;
        }
        super::write_from(key, ptr::null(), md, length)
    }
}

// SAFETY: Both keys are scalar values. The store serializes the swap.
#[unsafe(no_mangle)]
extern "C" fn pectin_nv_ean_swap(_: Object, first: u32, second: u32) -> u32 {
    swap(first, second)
}

// SAFETY: The key is a scalar and the store serializes removal.
#[unsafe(no_mangle)]
extern "C" fn pectin_nv_ean_erase(_: Object, key: u32) -> u32 {
    session::locked(super::NO_RESOURCES, |io, store| {
        store.erase(io, session::mode(), key)
    })
}

// SAFETY: Both native controllers notify the store after publishing their disk.
#[unsafe(no_mangle)]
extern "C" fn pectin_nv_attached() {
    session::attached();
}
