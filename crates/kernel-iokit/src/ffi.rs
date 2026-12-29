//! C linkage for native/pages.hpp.
#![allow(unsafe_code, reason = "C linkage and the kernel panic trap")]

use pectin_kernel_io_pages::IoPages;

// SAFETY: All arguments are scalars. Both sides check the IoPages layout returned by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_iokit_covering(physical: u64, bytes: usize, mask: u64) -> IoPages {
    IoPages::covering(physical, bytes, mask)
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
