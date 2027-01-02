//! C linkage for native/ethernet_policy.hpp. Native code owns the DMA rings.
#![allow(
    unsafe_code,
    reason = "C linkage, packed ioctl records, locked descriptor access and the kernel panic trap"
)]

mod descriptor;
mod ioctl;
mod phy;
mod queues;
mod receive;
mod transmit;

use core::mem::{align_of, offset_of, size_of};

use crate::gem::{self, Mode};
use crate::interface::{self, Checksum, FlagChange, Media, Operation, Request};
use crate::ring;

const _: () = {
    assert!(size_of::<Mode>() == 8 && align_of::<Mode>() == 4);
    assert!(offset_of!(Mode, mbps) == 0 && offset_of!(Mode, full) == 4);
    assert!(size_of::<Checksum>() == 8 && align_of::<Checksum>() == 4);
    assert!(offset_of!(Checksum, sum) == 4);
    assert!(size_of::<Operation>() == 4);
    assert!(size_of::<Request>() == 12 && align_of::<Request>() == 4);
    assert!(offset_of!(Request, pointer_offset) == 4 && offset_of!(Request, pointer_width) == 8);
    assert!(size_of::<FlagChange>() == 4 && align_of::<FlagChange>() == 1);
    assert!(offset_of!(FlagChange, engine) == 1 && offset_of!(FlagChange, promiscuous) == 2);
    assert!(offset_of!(FlagChange, running) == 3);
    assert!(size_of::<Media>() == 20 && align_of::<Media>() == 4);
    assert!(offset_of!(Media, mask) == 4 && offset_of!(Media, status) == 8);
    assert!(offset_of!(Media, active) == 12 && offset_of!(Media, count) == 16);
};

// SAFETY: The caller copies the full 64-bit mbuf packet length.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_valid_length(bytes: u64) -> bool {
    ring::valid_length(bytes)
}

// SAFETY: Both the link settings and receive flag are passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_configuration(link: Mode, promiscuous: bool) -> u32 {
    gem::configuration(link, promiscuous)
}

// SAFETY: The full Darwin command is copied. The checked Request contains offsets only.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_decode(command: u64) -> Request {
    interface::decode(command)
}

// SAFETY: The driver passes initialized flags and receives four booleans by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_changes(
    running: bool,
    promiscuous: bool,
    flags: u16,
) -> FlagChange {
    interface::changes(running, promiscuous, flags)
}

#[cfg(all(target_os = "none", feature = "native"))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
