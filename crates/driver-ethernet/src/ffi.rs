//! C linkage for native/ethernet_policy.hpp. Calls pass only values.
#![allow(unsafe_code, reason = "C linkage and the kernel panic trap")]

use core::mem::{align_of, offset_of, size_of};

use crate::gem::{self, Mode};
use crate::interface::{self, Checksum, FlagChange, Media, MediaReport, Operation, Request};

const _: () = {
    assert!(size_of::<Mode>() == 8 && align_of::<Mode>() == 4 && offset_of!(Mode, full) == 4);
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
    assert!(size_of::<MediaReport>() == 28 && align_of::<MediaReport>() == 4);
    assert!(offset_of!(MediaReport, copy_count) == 20 && offset_of!(MediaReport, result) == 24);
};

// SAFETY: Unique Ethernet symbol taking only scalar Clause 22 command fields.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_maintenance(op: u32, phy: u32, reg: u32, data: u16) -> u32 {
    gem::maintenance(op, phy, reg, data)
}

// SAFETY: Native code passes a copied PHY reading and an initialized Mode.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_negotiated(aux: i32, previous: Mode) -> Mode {
    gem::negotiated(aux, previous)
}

// SAFETY: Both the link settings and receive flag are passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_configuration(link: Mode, promiscuous: bool) -> u32 {
    gem::configuration(link, promiscuous)
}

// SAFETY: Native code passes the status word after acquiring the descriptor.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_checksum(status: u32) -> Checksum {
    interface::checksum(status)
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

// SAFETY: The native adapter copies the packed MTU field into a scalar.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_mtu(value: u32) -> u32 {
    interface::mtu(value)
}

// SAFETY: The native adapter reads up to five immutable words during copyout.
// Returning this array by value pulls in memcpy, which uses XNU's reserved x18.
#[unsafe(no_mangle)]
pub static pectin_ethernet_capabilities: [i32; 5] = interface::CAPABILITIES;

// SAFETY: Only the checked media report crosses back to C++. The native
// adapter retains the packed payload and the user-space list address.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_media(up: bool, link: Mode, capacity: i32) -> MediaReport {
    interface::media(up, link, capacity)
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
