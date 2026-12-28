//! C linkage for native/requests.hpp.
#![allow(
    unsafe_code,
    reason = "C linkage, a borrowed RP1 request header and the kernel panic trap"
)]

use core::mem::{align_of, offset_of, size_of};

use crate::requests::{self, RequestHeader};

const _: () = {
    assert!(size_of::<RequestHeader>() == 40 && align_of::<RequestHeader>() == 4);
    assert!(offset_of!(RequestHeader, version) == 0 && offset_of!(RequestHeader, target) == 4);
    assert!(offset_of!(RequestHeader, direction) == 8 && offset_of!(RequestHeader, bias) == 12);
    assert!(offset_of!(RequestHeader, level) == 16 && offset_of!(RequestHeader, mode) == 20);
    assert!(offset_of!(RequestHeader, hz) == 24 && offset_of!(RequestHeader, write_count) == 28);
    assert!(
        offset_of!(RequestHeader, read_count) == 32 && offset_of!(RequestHeader, timeout_ms) == 36
    );
};

// SAFETY: The native Interface has a fixed u8 representation. Both inputs are copied.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_gpio_accepts(port: u8, op: u32) -> bool {
    requests::accepts(port, op)
}

// SAFETY: The driver passes the operation, local user flag and UID by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_gpio_permits(op: u32, local_user: bool, uid: u32) -> bool {
    requests::permits(op, local_user, uid)
}

/// # Safety
/// Lend the aligned, initialized first ten words of an RP1Request without mutation
/// for the duration of the call.
// SAFETY: drivers/gpio/header.cpp copies the complete fixed-size request into a
// local variable before calling valid. Both sides check the header layout.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpio_valid(op: u32, request: &RequestHeader) -> bool {
    requests::valid(op, request)
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
