//! C linkage for native/board_identity.hpp. No caller storage escapes a call.
#![allow(
    unsafe_code,
    reason = "C linkage, native mailbox and output buffers and the kernel panic trap"
)]

use core::ffi::{CStr, c_char};
use core::mem::MaybeUninit;
use core::ptr;

use crate::firmware;
use crate::identity::{self, BoardRevision};

/// # Safety
/// A non-null reply must remain readable, initialized and immutable for the
/// measured byte count in a single allocation for the borrow.
unsafe fn reply_bytes<'a>(reply: *const u8, len: u32) -> &'a [u8] {
    if reply.is_null() || len as usize > isize::MAX as usize {
        return &[];
    }
    // SAFETY: The native caller measures through the initialized prefix only.
    unsafe { core::slice::from_raw_parts(reply, len as usize) }
}

/// # Safety
/// Supply a reply satisfying reply_bytes() and separate exclusive storage
/// for one aligned word for the duration of this call.
// SAFETY: sysinfo_pi5.cpp passes the local response and register destination.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_board_read_mr(
    reply: *const u8,
    len: u32,
    out: &mut MaybeUninit<u32>,
) -> bool {
    // SAFETY: gencmd initialized the measured prefix and the borrow ends here.
    let reply = unsafe { reply_bytes(reply, len) };
    let Some(value) = firmware::read_mr(reply) else {
        return false;
    };
    out.write(u32::from(value));
    true
}

/// # Safety
/// Supply a reply satisfying reply_bytes() and, for a non-null output, an
/// exclusive, disjoint allocation writable for cap bytes for this call.
// SAFETY: sysinfo_pi5.cpp uses a separate buffer for the formatted version.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_board_version_line(
    reply: *const u8,
    len: u32,
    lines: u32,
    out: *mut MaybeUninit<u8>,
    cap: u32,
) -> bool {
    if out.is_null() || cap == 0 || cap as usize > isize::MAX as usize {
        return false;
    }
    // SAFETY: The native response stays immutable while the output is filled.
    let reply = unsafe { reply_bytes(reply, len) };
    // SAFETY: The byte-aligned storage may be uninitialized and is exclusively borrowed.
    let output = unsafe { core::slice::from_raw_parts_mut(out, cap as usize) };
    firmware::version_line(reply, lines, output)
}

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
