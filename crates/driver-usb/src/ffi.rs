//! Synchronous C++ interface declared in native/usb.hpp.
#![allow(unsafe_code, reason = "C linkage and native MMIO and delay callbacks")]

use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};

use crate::bridge::Bridge;
use crate::dma::{self, Pages, Transfer};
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
    assert!(size_of::<Bridge>() == 512 && align_of::<Bridge>() == 1);
    assert!(size_of::<Transfer>() == 16 && align_of::<Transfer>() == 8);
    assert!(offset_of!(Transfer, offset) == 0 && offset_of!(Transfer, remaining) == 8);
    assert!(size_of::<Pages>() == 12 && align_of::<Pages>() == 4);
    assert!(offset_of!(Pages, first_bytes) == 0 && offset_of!(Pages, full_pages) == 4);
    assert!(offset_of!(Pages, last_bytes) == 8 && size_of::<usize>() == 8);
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

// SAFETY: The caller passes only descriptor lengths and receives a cursor by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_usb_dma_transfer(total: u64, offset: u64, length: u64) -> Transfer {
    Transfer::new(total, offset, length)
}

// SAFETY: usb.hpp passes null for a standalone range or lends its exclusive,
// initialized cursor for this call. The physical address is never dereferenced.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_usb_dma_pages(
    physical: u64,
    length: u64,
    transfer: Option<&mut Transfer>,
) -> Pages {
    dma::pages(physical, length, transfer)
}

// SAFETY: Both values are LP64 integers. No memory is accessed through the address.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_usb_dma_capacity(address: usize, bytes: usize) -> usize {
    dma::capacity(address, bytes)
}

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

// apple_usb_bridge.hpp owns a live, initialized Bridge. After construction,
// production callers access its bytes only through these synchronous calls.
// AtomicU8 has the size, alignment and valid bit patterns of uint8_t.

// SAFETY: The native bridge matches the checked layout and is shared only for this call.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_usb_config_read(
    bridge: &Bridge,
    space: u32,
    offset: u32,
    width: u32,
) -> u32 {
    bridge.read(space, offset, width)
}

// SAFETY: The separate, immutable kWriteMask covers all 256 configuration bytes.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_usb_config_write(
    bridge: &Bridge,
    mask: &[u8; 256],
    space: u32,
    offset: u32,
    width: u32,
    value: u32,
) {
    bridge.write(mask, space, offset, width, value);
}

// SAFETY: The native bridge is shared for this call. The device number is passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_usb_controller(bridge: &Bridge, device: u32) -> i32 {
    bridge.controller(device)
}

// SAFETY: The native bridge is shared for this call. Prestart supplies PCI space by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_usb_controller_for_space(bridge: &Bridge, space: u32) -> i32 {
    bridge.controller_for_space(space)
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
