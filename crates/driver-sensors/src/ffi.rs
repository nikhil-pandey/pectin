//! Freestanding panic trap.
#![allow(unsafe_code, reason = "freestanding panic trap")]

#[cfg(all(target_os = "none", feature = "native"))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
