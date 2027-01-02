//! C linkage for native/board_identity.hpp. No caller storage escapes a call.
#![allow(
    unsafe_code,
    reason = "C linkage, native mailbox and output buffers and the kernel panic trap"
)]

use core::ffi::{CStr, c_char};
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::ptr;
use pectin_platform_mailbox_channel::Channel;

use crate::firmware;
use crate::identity::{self, BoardRevision};

// SAFETY: Pin control callers supply the firmware board revision by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_board_is_d0(revision: u32) -> bool {
    identity::is_d0(revision)
}

#[repr(C)]
pub struct Register {
    vendor: *const c_char,
    value: u32,
    density_gb: u32,
    width: u32,
    valid: bool,
    malformed: bool,
}

const _: () = {
    assert!(size_of::<Register>() == 24 && align_of::<Register>() == 8);
    assert!(offset_of!(Register, vendor) == 0 && offset_of!(Register, value) == 8);
    assert!(offset_of!(Register, density_gb) == 12 && offset_of!(Register, width) == 16);
    assert!(offset_of!(Register, valid) == 20 && offset_of!(Register, malformed) == 21);
};

/// # Safety
/// Lend a live, unlocked channel and a disjoint, initialized reply buffer
/// exclusively until return. Any returned vendor label has static lifetime.
// SAFETY: The board caller owns the scratch buffer used for diagnostics.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_board_register(
    channel: &Channel,
    number: u8,
    reply: &mut [u8; 160],
) -> Register {
    let result = firmware::register(channel, number, reply);
    let valid = result.is_ok();
    let malformed = matches!(result, Err(firmware::ReadError::Malformed));
    let value = result.unwrap_or(0);
    let vendor = if number == 5 && valid {
        firmware::vendor(value).map_or(ptr::null(), CStr::as_ptr)
    } else {
        ptr::null()
    };
    let (density_gb, width) = if number == 8 && valid {
        firmware::geometry(value)
    } else {
        (0, 16)
    };
    Register {
        vendor,
        value: value.into(),
        density_gb,
        width,
        valid,
        malformed,
    }
}

/// # Safety
/// Lend an unlocked channel and disjoint, exclusively writable output.
// SAFETY: The board caller supplies its full 128-byte version buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_board_version(
    channel: &Channel,
    bootloader: bool,
    output: &mut [MaybeUninit<u8>; 128],
) -> bool {
    firmware::version(channel, bootloader, output)
}

/// # Safety
/// Lend a live, unlocked channel and a separate initialized, exclusive buffer.
// SAFETY: The board caller supplies its full 1024-byte EEPROM buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_board_config(channel: &Channel, output: &mut [u8; 1024]) -> u32 {
    firmware::config(channel, output)
}

/// # Safety
/// For a supported revision and capacity, a non-null output must be exclusively
/// borrowed and initialized for `cap` bytes in one allocation. Supply a disjoint writable pointer
/// for the static, immutable SoC label or null result.
// SAFETY: publish_product_name supplies a zeroed name array and a separate SoC pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_board_product(
    revision: u32,
    out: *mut u8,
    cap: u32,
    soc: &mut MaybeUninit<*const c_char>,
) -> bool {
    let Some(board) = BoardRevision::decode(revision) else {
        soc.write(ptr::null());
        return false;
    };
    soc.write(board.decode_soc_name().map_or(ptr::null(), CStr::as_ptr));
    if out.is_null()
        || cap < identity::MIN_PRODUCT_NAME_CAPACITY
        || cap as usize > isize::MAX as usize
    {
        return false;
    }
    // SAFETY: The caller supplies an initialized, exclusive byte range. Its
    // length is bounded above by the slice size limit.
    let output = unsafe { core::slice::from_raw_parts_mut(out, cap as usize) };
    board.format_product_name(output);
    true
}

/// # Safety
/// Supply exclusive, aligned storage for one possibly uninitialized word.
// SAFETY: publish_chip_revision lends its local revision word.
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
// SAFETY: publish_housing_color lends its four-word color array.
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
