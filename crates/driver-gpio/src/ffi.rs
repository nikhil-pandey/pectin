//! C linkage for the RP1 GPIO adapters in native/.
#![allow(
    unsafe_code,
    reason = "C linkage, a borrowed RP1 request header and the kernel panic trap"
)]

use core::mem::{align_of, offset_of, size_of};

use crate::events::{Collection, Events};
use crate::pins::{self, Mux};
use crate::requests::{self, Inventory, RequestHeader};

const _: () = {
    assert!(size_of::<Events>() == 8 && align_of::<Events>() == 4);
    assert!(offset_of!(Events, rising) == 0 && offset_of!(Events, falling) == 4);
    assert!(size_of::<Collection>() == 8 && align_of::<Collection>() == 4);
    assert!(offset_of!(Collection, edges) == 0 && offset_of!(Collection, ready) == 4);
    assert!(size_of::<Mux>() == 8 && align_of::<Mux>() == 4);
    assert!(offset_of!(Mux, control) == 0 && offset_of!(Mux, pad) == 4);
    assert!(size_of::<Inventory>() == 20 && align_of::<Inventory>() == 4);
    assert!(offset_of!(Inventory, reserved) == 0 && offset_of!(Inventory, claimed) == 4);
    assert!(offset_of!(Inventory, i2c_hz) == 8 && offset_of!(Inventory, spi_mask) == 12);
    assert!(offset_of!(Inventory, interrupts) == 16);
    assert!(size_of::<RequestHeader>() == 40 && align_of::<RequestHeader>() == 4);
    assert!(offset_of!(RequestHeader, version) == 0 && offset_of!(RequestHeader, target) == 4);
    assert!(offset_of!(RequestHeader, direction) == 8 && offset_of!(RequestHeader, bias) == 12);
    assert!(offset_of!(RequestHeader, level) == 16 && offset_of!(RequestHeader, mode) == 20);
    assert!(offset_of!(RequestHeader, hz) == 24 && offset_of!(RequestHeader, write_count) == 28);
    assert!(
        offset_of!(RequestHeader, read_count) == 32 && offset_of!(RequestHeader, timeout_ms) == 36
    );
};

// SAFETY: The driver copies the controller and claim state under its lock or before publication.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_gpio_inventory(
    port: u8,
    reserved: u32,
    claimed: u32,
    enabled: u32,
    i2c_hz: u32,
    spi0_hz: u32,
    spi1_hz: u32,
) -> Inventory {
    requests::inventory(port, reserved, claimed, enabled, i2c_hz, [spi0_hz, spi1_hz])
}

// SAFETY: The interrupt handler passes both counters and the sampled edge bits by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_gpio_record_edges(events: Events, edges: u32) -> Events {
    events.record(edges)
}

// SAFETY: Only the counter snapshot and wait flag cross the ABI. The wait address stays native.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_gpio_collect_edges(events: Events, wait: bool) -> Collection {
    events.collect(wait)
}

// SAFETY: The caller passes scalar masks and a presence flag. The client stays native.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_gpio_claim_mask(
    pin: u32,
    has_client: bool,
    reserved: u32,
    used: u32,
) -> u32 {
    pins::claim_mask(pin, has_client, reserved, used)
}

// SAFETY: The control word and output-enable state are copied from the saved pin.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_gpio_pin_available(control: u32, enabled: bool) -> bool {
    pins::pin_available(control, enabled)
}

// SAFETY: Only sampled register values and scalar settings cross this fixed-layout ABI.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_gpio_mux(
    control: u32,
    pad: u32,
    function: u32,
    bias: u32,
    fast: bool,
) -> Mux {
    pins::mux(control, pad, function, bias, fast)
}

// SAFETY: The native Interface has a fixed u8 representation. Both inputs are copied.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_gpio_accepts(port: u8, op: u32) -> bool {
    requests::accepts(port, op)
}

// SAFETY: The driver passes the operation, local user flag and UID by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_gpio_permits(op: u32, local_user: bool, uid: u32) -> bool {
    requests::permits(op, local_user, uid)
}

/// # Safety
/// Lend the aligned, initialized first ten words of an RP1Request without mutation
/// for the duration of the call.
// SAFETY: drivers/gpio/header.cpp copies the complete fixed-size request into a
// local variable before calling valid. Both sides check the header layout.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gpio_valid(op: u32, request: &RequestHeader) -> bool {
    requests::valid(op, request)
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
