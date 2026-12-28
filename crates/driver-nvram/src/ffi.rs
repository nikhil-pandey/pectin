//! C linkage for native/bank.hpp.
#![allow(unsafe_code, reason = "C linkage and the kernel panic trap")]

use crate::bank;

// SAFETY: The NVRAM controller passes all three unsigned byte counts by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvram_in_bank(offset: u64, length: u64, size: u64) -> bool {
    bank::in_bank(offset, length, size)
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
