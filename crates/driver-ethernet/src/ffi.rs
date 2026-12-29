//! C linkage for native/ethernet_policy.hpp. Calls pass only values.
#![allow(unsafe_code, reason = "C linkage and the kernel panic trap")]

use core::mem::{align_of, offset_of, size_of};

use crate::gem::{self, LinkChange, Mode, PhySample};
use crate::interface::{self, Checksum, FlagChange, Media, MediaReport, Operation, Request};
use crate::ring::{self, Frame, Gather, Receive, Retirement, Secondary, Transmit};

const _: () = {
    assert!(size_of::<Receive>() == 8 && align_of::<Receive>() == 4);
    assert!(offset_of!(Receive, low) == 0 && offset_of!(Receive, high) == 4);
    assert!(size_of::<Transmit>() == 16 && align_of::<Transmit>() == 4);
    assert!(offset_of!(Transmit, slot) == 0 && offset_of!(Transmit, low) == 4);
    assert!(offset_of!(Transmit, high) == 8 && offset_of!(Transmit, status) == 12);
    assert!(size_of::<Frame>() == 8 && align_of::<Frame>() == 4);
    assert!(offset_of!(Frame, bytes) == 0 && offset_of!(Frame, complete) == 4);
    assert!(offset_of!(Frame, deliver) == 5);
    assert!(size_of::<Gather>() == 8 && align_of::<Gather>() == 4);
    assert!(offset_of!(Gather, count) == 0 && offset_of!(Gather, linear) == 4);
    assert!(offset_of!(Gather, ready) == 5);
    assert!(size_of::<Retirement>() == 8 && align_of::<Retirement>() == 4);
    assert!(offset_of!(Retirement, descriptors) == 0 && offset_of!(Retirement, busy) == 4);
    assert!(size_of::<Secondary>() == 16 && align_of::<Secondary>() == 4);
    assert!(offset_of!(Secondary, offset) == 0 && offset_of!(Secondary, rx) == 4);
    assert!(offset_of!(Secondary, tx) == 8 && offset_of!(Secondary, enabled) == 12);

    assert!(size_of::<PhySample>() == 3 && align_of::<PhySample>() == 1);
    assert!(offset_of!(PhySample, responding) == 0 && offset_of!(PhySample, changed) == 1);
    assert!(offset_of!(PhySample, up) == 2);
    assert!(size_of::<Mode>() == 8 && align_of::<Mode>() == 4 && offset_of!(Mode, full) == 4);
    assert!(size_of::<LinkChange>() == 12 && align_of::<LinkChange>() == 4);
    assert!(offset_of!(LinkChange, mode) == 0 && offset_of!(LinkChange, link_changed) == 8);
    assert!(offset_of!(LinkChange, changed) == 9);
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

// SAFETY: Ring positions and the native power-of-two mask are passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_available(head: u32, tail: u32, mask: u32) -> u32 {
    ring::available(head, tail, mask)
}

// SAFETY: Only copied cursor values cross the ABI.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_advance(head: u32, count: u32, mask: u32) -> u32 {
    ring::advance(head, count, mask)
}

// SAFETY: The native owner performs the actual descriptor store.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_idle(slot: u32, mask: u32) -> u32 {
    ring::idle(slot, mask)
}

// SAFETY: The DMA address is an integer. Only the two checked words are returned.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_receive(address: u64, slot: u32, mask: u32) -> Receive {
    ring::receive(address, slot, mask)
}

// SAFETY: The native driver copies one fragment and retains all DMA memory.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_transmit(
    address: u64,
    bytes: u32,
    head: u32,
    remaining: u32,
    count: u32,
    mask: u32,
) -> Transmit {
    ring::transmit(address, bytes, head, remaining, count, mask)
}

// SAFETY: The native caller passes the acquired status and buffer capacity by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_received(status: u32, capacity: u32) -> Frame {
    ring::received(status, capacity)
}

// SAFETY: The caller copies the full 64-bit mbuf packet length.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_valid_length(bytes: u64) -> bool {
    ring::valid_length(bytes)
}

// SAFETY: No mbuf, mapping or copy buffer enters Rust.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_gather(
    count: u32,
    unmappable: bool,
    available: u32,
    busy: bool,
) -> Gather {
    ring::gather(count, unmappable, available, busy)
}

// SAFETY: The driver passes copied metadata under the TX lock.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_retire(count: u32, linear: bool, busy: bool) -> Retirement {
    ring::retire(count, linear, busy)
}

// SAFETY: Native code reads TBQP and passes the low address words as integers.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_restart(pointer: u32, base: u32, head: u32, mask: u32) -> bool {
    ring::restart(pointer, base, head, mask)
}

// SAFETY: Native code retains the register mapping and parked descriptors.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_secondary(index: u32, enabled: u32, parked: u64) -> Secondary {
    ring::secondary(index, enabled, parked)
}

// SAFETY: Unique Ethernet symbol taking only scalar Clause 22 command fields.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_maintenance(op: u32, phy: u32, reg: u32, data: u16) -> u32 {
    gem::maintenance(op, phy, reg, data)
}

// SAFETY: The native caller copies one signed MDIO result, including timeouts.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_mdio_valid(value: i32) -> bool {
    gem::mdio_valid(value)
}

// SAFETY: The status word and previous PHY state are passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_phy_sample(
    bmsr: i32,
    known: bool,
    responding: bool,
) -> PhySample {
    gem::phy_sample(bmsr, known, responding)
}

// SAFETY: Only copied PHY readings, flags and the layout-checked Mode cross the ABI.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_ethernet_link_change(
    aux: i32,
    previous: Mode,
    was_up: bool,
    up: bool,
) -> LinkChange {
    gem::link_change(aux, previous, was_up, up)
}

// SAFETY: The host fixture passes a copied PHY reading and an initialized Mode.
#[cfg(not(target_os = "none"))]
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
