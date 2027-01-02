//! Darwin's packed ifreq and ifmediareq records, from drivers/ethernet/interface.hpp
//! at 18b1e532. The list address is an integer owned by the requesting process.
use crate::gem::Mode;
use crate::interface::{self, Media, Operation, Request};
use core::ffi::c_void;
use core::mem::offset_of;

const NAME_BYTES: usize = 16;
type CopyOut = unsafe extern "C" fn(*const c_void, u64, usize) -> i32;

/// # Safety
/// The payload is null or holds a readable four-byte MTU after the name.
unsafe fn mtu(payload: *const u8) -> u32 {
    if payload.is_null() {
        return 0;
    }
    // SAFETY: A packed ifreq has no alignment guarantee. Read just the MTU.
    let value = unsafe { payload.add(NAME_BYTES).cast::<u32>().read_unaligned() };
    interface::mtu(value)
}

/// # Safety
/// Supply the request from decode and either null or the corresponding
/// writable Darwin record. Its count and any requested list address must be
/// initialized. No other code may access the output during the update.
unsafe fn report(
    request: &Request,
    payload: *mut u8,
    up: bool,
    link: Mode,
    copy: impl FnOnce(&[i32], u64) -> i32,
) -> i32 {
    const EINVAL: i32 = 22;
    if payload.is_null() || !matches!(request.operation, Operation::Media) {
        return EINVAL;
    }
    // SAFETY: Every supported variant begins with the same five packed
    // words after the name. Only the caller's list capacity is read here.
    let media = unsafe { payload.add(NAME_BYTES) };
    // SAFETY: The input count is initialized and potentially unaligned.
    let capacity = unsafe {
        media
            .add(offset_of!(Media, count))
            .cast::<i32>()
            .read_unaligned()
    };
    if capacity < 0 {
        return EINVAL;
    }
    let plan = interface::media(up, link, capacity);
    // SAFETY: The five fields occupy exactly the writable 20-byte prefix.
    // Publish the required count even on E2BIG and copyout errors.
    unsafe { media.cast::<Media>().write_unaligned(plan.media) };
    if capacity == 0 {
        return 0;
    }
    // SAFETY: decode selects the 32-bit, packed 64-bit or padded 64-bit
    // layout from the full command. The pointer follows all five words.
    let list = unsafe {
        let slot = payload.add(request.pointer_offset as usize);
        if request.pointer_width == 4 {
            u64::from(slot.cast::<u32>().read_unaligned())
        } else {
            slot.cast::<u64>().read_unaligned()
        }
    };
    if list != 0 {
        let error = copy(&interface::CAPABILITIES[..plan.copy_count as usize], list);
        if error != 0 {
            return error;
        }
    }
    plan.result
}

// SAFETY: macb_ioctl supplies the original SIOCSIFMTU record or null.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ethernet_mtu(payload: *const u8) -> u32 {
    // SAFETY: The native dispatcher has matched the 32-byte ifreq.
    unsafe { mtu(payload) }
}

// SAFETY: The native dispatcher pairs a decoded media request with its
// original kernel buffer and the synchronous XNU copyout entry point.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ethernet_media(
    request: Request,
    payload: *mut u8,
    up: bool,
    link: Mode,
    copy: CopyOut,
) -> i32 {
    // SAFETY: The payload satisfies report's contract. The immutable words
    // remain live through copyout, which validates the user address.
    unsafe {
        report(&request, payload, up, link, |words, destination| {
            copy(words.as_ptr().cast(), destination, size_of_val(words))
        })
    }
}

#[cfg(test)]
mod sdk;
#[cfg(test)]
mod tests;
