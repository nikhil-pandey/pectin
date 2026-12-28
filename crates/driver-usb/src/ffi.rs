//! Synchronous C++ interface declared in native/usb.hpp.
#![allow(unsafe_code, reason = "C linkage and native MMIO and delay callbacks")]

use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};

use crate::bridge::{self, Access, Address};
use crate::handoff::{self, Capabilities, Register, Registers, Tuning};

// The native caller lends the register mapping for one probe or reset.
// Only the reset accesses registers relative to the operational base.
#[repr(C)]
pub struct Callbacks {
    context: *mut c_void,
    read: unsafe extern "C" fn(*mut c_void, u32) -> u32,
    write: unsafe extern "C" fn(*mut c_void, u32, u32),
    operational: u32,
}

const _: () = {
    assert!(size_of::<Callbacks>() == 32 && align_of::<Callbacks>() == 8);
    assert!(offset_of!(Callbacks, context) == 0 && offset_of!(Callbacks, read) == 8);
    assert!(offset_of!(Callbacks, write) == 16 && offset_of!(Callbacks, operational) == 24);
    assert!(size_of::<Address>() == 16 && align_of::<Address>() == 4);
    assert!(offset_of!(Address, bus) == 0 && offset_of!(Address, dev) == 4);
    assert!(offset_of!(Address, function) == 8 && offset_of!(Address, reg) == 12);
    assert!(size_of::<Access>() == 8 && align_of::<Access>() == 4);
    assert!(offset_of!(Access, count) == 0 && offset_of!(Access, value) == 4);
    assert!(size_of::<Capabilities>() == 20 && align_of::<Capabilities>() == 4);
    assert!(offset_of!(Capabilities, operational) == 0 && offset_of!(Capabilities, version) == 4);
    assert!(offset_of!(Capabilities, synopsys) == 8 && offset_of!(Capabilities, runtime) == 12);
    assert!(offset_of!(Capabilities, interrupters) == 16);
    assert!(size_of::<Tuning>() == 8 && align_of::<Tuning>() == 1);
    assert!(offset_of!(Tuning, pipe_limit) == 0 && offset_of!(Tuning, tx_burst) == 1);
    assert!(offset_of!(Tuning, tx_packets) == 2 && offset_of!(Tuning, rx_detect_p3_off) == 3);
    assert!(offset_of!(Tuning, nak_fs) == 4 && offset_of!(Tuning, park_ss) == 5);
    assert!(offset_of!(Tuning, park_hs) == 6 && offset_of!(Tuning, park_fsls) == 7);
};

impl Registers for Callbacks {
    fn read(&self, register: Register) -> u32 {
        // SAFETY: The native adapter pairs the reader with the live mapping
        // covering the fixed registers and supplied operational offsets.
        unsafe { (self.read)(self.context, register.offset(self.operational)) }
    }

    fn write(&self, register: Register, value: u32) {
        // SAFETY: The same mapping stays under native bring-up ownership.
        unsafe { (self.write)(self.context, register.offset(self.operational), value) }
    }
}

// SAFETY: usb.hpp passes scalar PCI fields and receives a checked by-value layout.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_usb_decode(space: u32, offset: u32) -> Address {
    bridge::decode(space, offset)
}

// SAFETY: The address is passed by value with the checked layout in usb.hpp.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_usb_function_valid(address: Address) -> bool {
    bridge::function_valid(address)
}

// SAFETY: usb.hpp passes scalar fields and receives the checked access layout by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_usb_config_access(present: bool, reg: u32, width: u32) -> Access {
    bridge::access(present, reg, width)
}

// SAFETY: usb.hpp passes the partial result, byte and index by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_usb_config_read(value: u32, byte: u8, index: u8) -> u32 {
    bridge::read(value, byte, index)
}

// SAFETY: usb.hpp passes the current byte, mask, value and index by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_usb_config_write(byte: u8, mask: u8, value: u32, index: u8) -> u8 {
    bridge::write(byte, mask, value, index)
}

// SAFETY: Only the selected BAR value crosses the ABI.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_usb_controller(bar: u32) -> i32 {
    bridge::controller(bar)
}

// SAFETY: usb.hpp supplies the capability fields by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_usb_valid(operational: u32, version: u32) -> bool {
    handoff::valid(operational, version)
}

// SAFETY: usb.hpp supplies the Synopsys ID by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_usb_dwc3(synopsys: u32) -> bool {
    handoff::dwc3(synopsys)
}

/// # Safety
/// Supply a live immutable callback record paired with a 64 KiB xHCI mapping.
/// The non-throwing callbacks must support synchronous reads and writes of
/// the xHCI capability and DWC3 global registers throughout this call.
// SAFETY: usb.hpp lends the controller and passes initialized tuning by value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_usb_probe(io: &Callbacks, tuning: Tuning) -> Capabilities {
    handoff::probe(io, tuning)
}

/// # Safety
/// Supply the same live mapping and callbacks as for probe, with the controller's
/// operational offset valid for aligned USBCMD and USBSTS accesses. The delay
/// callback and its context must stay paired, live and non-throwing until return.
// SAFETY: usb.hpp lends the controller and delay object synchronously.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_usb_prepare_handoff(
    io: &Callbacks,
    delay_context: *const c_void,
    delay: unsafe extern "C" fn(*const c_void, u32),
) -> bool {
    handoff::prepare_handoff(io, |interval| {
        // SAFETY: The native delay object is live for the duration of the wait.
        unsafe { delay(delay_context, interval) }
    })
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
