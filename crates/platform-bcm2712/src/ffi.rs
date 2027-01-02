//! Native BCM2712 revision query used by the power button and wireless drivers.
#![allow(unsafe_code, reason = "C linkage and the standalone kernel panic trap")]

// SAFETY: Pin control callers supply the firmware board revision by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_board_is_d0(revision: u32) -> bool {
    crate::is_d0(revision)
}

#[cfg(all(feature = "native", target_os = "none"))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
