//! C linkage for the RP1 GPIO adapters in native/.
#![allow(
    unsafe_code,
    reason = "C linkage, borrowed RP1 state, native MMIO callbacks and the kernel panic trap"
)]

use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};

use crate::events::{Collection, Events};
use crate::pins::{Claims, Pin, Region, Register, Registers};
use crate::requests::{self, Inventory, RequestHeader};

// A stack-local descriptor for one operation. The three region pointers
// refer to live MmioRegion objects owned by the native controller.
#[repr(C)]
struct PinRegisters {
    control: *const c_void,
    pads: *const c_void,
    rio: *const c_void,
    read: unsafe extern "C" fn(*const c_void, u32) -> u32,
    write: unsafe extern "C" fn(*const c_void, u32, u32),
}

impl PinRegisters {
    fn address(&self, register: Register) -> (*const c_void, u32) {
        let (region, offset) = register.address();
        let context = match region {
            Region::Control => self.control,
            Region::Pads => self.pads,
            Region::Rio => self.rio,
        };
        (context, offset)
    }
}

impl Registers for PinRegisters {
    fn read(&self, register: Register) -> u32 {
        let (region, offset) = self.address(register);
        // SAFETY: Bank::registers lends the mapped regions for this call.
        // Checked pins bound aligned reads to control 0x11c, pads 0x70 and
        // RIO 0x04. MmioRegion::rd32 performs a volatile load then dmb ld.
        unsafe { (self.read)(region, offset) }
    }

    fn write(&mut self, register: Register, value: u32) {
        let (region, offset) = self.address(register);
        // SAFETY: The driver maps 0x4000 bytes each for control and RIO
        // (including aliases through 0x3004) and 0x80 for pads. Register
        // offsets are aligned. wr32 brackets its store with dmb st and dsb sy.
        unsafe { (self.write)(region, offset, value) }
    }
}

const _: () = {
    assert!(size_of::<Events>() == 8 && align_of::<Events>() == 4);
    assert!(offset_of!(Events, rising) == 0 && offset_of!(Events, falling) == 4);
    assert!(size_of::<Collection>() == 8 && align_of::<Collection>() == 4);
    assert!(offset_of!(Collection, edges) == 0 && offset_of!(Collection, ready) == 4);
    assert!(size_of::<PinRegisters>() == 40 && align_of::<PinRegisters>() == 8);
    assert!(offset_of!(PinRegisters, control) == 0 && offset_of!(PinRegisters, pads) == 8);
    assert!(offset_of!(PinRegisters, rio) == 16 && offset_of!(PinRegisters, read) == 24);
    assert!(offset_of!(PinRegisters, write) == 32);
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

/// # Safety
/// Lend a live Bank::registers descriptor and a disjoint, initialized
/// event record exclusively under the native edge lock for this call.
// SAFETY: gpioInterrupt holds the lock through the sample, clear and wakeup.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpio_capture_edges(
    io: &mut PinRegisters,
    number: u32,
    events: &mut Events,
) -> bool {
    let Some(pin) = Pin::new(number) else {
        return false;
    };
    events.capture(io, pin)
}

// SAFETY: Only the counter snapshot and wait flag cross the ABI. The wait address stays native.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_gpio_collect_edges(events: Events, wait: bool) -> Collection {
    events.collect(wait)
}

/// # Safety
/// Lend a live Bank::registers descriptor with synchronous callbacks
/// and all three mappings valid until return.
// SAFETY: The native driver samples the mapped bank before publication.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpio_available(io: &PinRegisters, number: u32) -> bool {
    Pin::new(number).is_some_and(|pin| pin.available(io))
}

/// # Safety
/// Lend the initialized Bank::registers descriptor exclusively for the
/// call. Its mappings and callbacks must remain valid until return.
// SAFETY: The native driver configures the reserved bus and UART pins at startup.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpio_mux_pin(
    io: &mut PinRegisters,
    number: u32,
    function: u32,
    bias: u32,
    output: bool,
    high: bool,
    fast: bool,
) {
    if let Some(pin) = Pin::new(number) {
        pin.mux(io, function, bias, output.then_some(high), fast);
    }
}

/// # Safety
/// Lend disjoint, initialized Claims and Bank::registers exclusively
/// under the service lock. Keep the mappings live and callbacks synchronous.
// SAFETY: dispatch holds the lock. The callbacks only touch mapped IO
// and the client identity is stored in the controller without dereferencing.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpio_claim(
    claims: &mut Claims,
    io: &mut PinRegisters,
    number: u32,
    client: *mut c_void,
    bias: u32,
    output: bool,
    high: bool,
) -> bool {
    claims.claim(io, number, client, bias, output.then_some(high))
}

/// # Safety
/// Lend disjoint, initialized Claims and Bank::registers exclusively
/// under the service lock. Keep the mappings live and callbacks synchronous.
// SAFETY: releasePin stops any watch before lending the ownership table.
// The callbacks only access mapped IO, leaving that table exclusively borrowed.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpio_release(
    claims: &mut Claims,
    io: &mut PinRegisters,
    number: u32,
    client: *mut c_void,
) {
    claims.release(io, number, client);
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

#[cfg(all(target_os = "none", feature = "native"))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
