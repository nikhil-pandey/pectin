//! RP1 pin selection, mux settings, edge events and expansion bus request checks.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

#[cfg(target_os = "none")]
mod bus;
#[cfg(target_os = "none")]
mod client;
#[cfg(target_os = "none")]
mod console;
#[cfg(target_os = "none")]
mod controller;
#[cfg(target_os = "none")]
mod edges;
pub mod events;
#[cfg(target_os = "none")]
pub mod interrupts;
pub mod pins;
#[cfg(target_os = "none")]
mod publication;
pub mod requests;
#[cfg(target_os = "none")]
mod setup;

#[cfg(target_os = "none")]
pub use console::{Console, prepare_console};
#[cfg(target_os = "none")]
pub use setup::{Serial, Startup, setup};

#[cfg(test)]
mod tests;

#[cfg(all(target_os = "none", feature = "native"))]
#[panic_handler]
#[allow(unsafe_code, reason = "Freestanding kernel panic trap")]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
