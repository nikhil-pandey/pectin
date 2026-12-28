//! C linkage for native/line.hpp. The driver retains both queues.
#![allow(unsafe_code, reason = "C linkage and the kernel panic trap")]

use core::mem::{align_of, offset_of, size_of};

use crate::line::{self, Line};

const _: () = {
    assert!(size_of::<Line>() == 20 && align_of::<Line>() == 4);
    assert!(offset_of!(Line, rate) == 0 && offset_of!(Line, bits) == 4);
    assert!(offset_of!(Line, parity) == 8 && offset_of!(Line, stops) == 12);
    assert!(offset_of!(Line, send_break) == 16);
};

// SAFETY: The driver passes an initialized copy of the checked Line layout.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_serial_divisor(line: Line) -> u32 {
    line.divisor()
}

// SAFETY: Same native Line layout and by-value transfer as divisor.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_serial_valid(line: Line) -> bool {
    line.valid()
}

// SAFETY: Same native Line layout and by-value transfer as divisor.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_serial_format(line: Line) -> u32 {
    line.format()
}

// SAFETY: The native queue passes a single copied PL011 sample.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_serial_receive_event(sample: u32) -> u32 {
    line::receive_event(sample)
}

// SAFETY: Only the two scalar queue dimensions cross the interface.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_serial_queue_flags(count: u32, capacity: u32) -> u32 {
    line::queue_flags(count, capacity)
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
