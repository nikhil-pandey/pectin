//! DesignWare I²C timing for the RP1 camera and expansion header buses, and header transactions.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod ffi;
mod timing;
mod transaction;

#[cfg(target_os = "none")]
#[panic_handler]
#[allow(unsafe_code, reason = "Freestanding kernel panic trap")]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
