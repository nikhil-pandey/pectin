//! RP1 camera capture and virtual UVC protocol.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod capture;
mod ffi;
mod i2c;
mod image;
mod sensor;
mod uvc;

#[cfg(test)]
mod tests;

#[cfg(target_os = "none")]
#[panic_handler]
#[allow(unsafe_code, reason = "Freestanding kernel panic trap")]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap again if resumed. Production
    // object validation rejects reachable panic paths.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
