//! C linkage for native/board_identity.hpp. No caller storage escapes a call.
#![allow(
    unsafe_code,
    reason = "C linkage, native output buffers and the kernel panic trap"
)]

use core::ffi::{CStr, c_char};
use core::mem::MaybeUninit;
use core::ptr;

use crate::identity::{self, BoardRevision};

/// # Safety
/// For a supported revision and capacity, a non-null output must be exclusively
/// writable for `cap` bytes in one allocation for this call.
// SAFETY: The native wrapper forwards the caller's name buffer and byte capacity.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_board_format_product_name(
    revision: u32,
    out: *mut MaybeUninit<u8>,
    cap: u32,
) -> bool {
    let Some(board) = BoardRevision::decode(revision) else {
        return false;
    };
    if out.is_null()
        || cap < identity::MIN_PRODUCT_NAME_CAPACITY
        || cap as usize > isize::MAX as usize
    {
        return false;
    }
    // SAFETY: Bytes have alignment one and need no initialization. The caller
    // supplies the exclusive range, bounded above by the slice size limit.
    let output = unsafe { core::slice::from_raw_parts_mut(out, cap as usize) };
    board.format_product_name(output);
    true
}

// SAFETY: The native caller receives a static, immutable C string or null.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_board_decode_soc_name(revision: u32) -> *const c_char {
    BoardRevision::decode(revision)
        .and_then(|board| board.decode_soc_name())
        .map_or(ptr::null(), CStr::as_ptr)
}

/// # Safety
/// Supply exclusive, aligned storage for one possibly uninitialized word.
// SAFETY: The C++ wrapper takes a reference to the destination word.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_board_decode_chip_revision(
    product_id: u32,
    out: &mut MaybeUninit<u32>,
) -> bool {
    let Some(revision) = identity::decode_chip_revision(product_id) else {
        return false;
    };
    out.write(revision);
    true
}

/// # Safety
/// Supply exclusive, aligned storage for four possibly uninitialized words.
// SAFETY: The C++ wrapper takes a reference to the complete four-word array.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_board_format_housing_color(
    revision: u32,
    out: &mut MaybeUninit<[u32; 4]>,
) -> bool {
    let Some(board) = BoardRevision::decode(revision) else {
        return false;
    };
    out.write(board.format_housing_color());
    true
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
