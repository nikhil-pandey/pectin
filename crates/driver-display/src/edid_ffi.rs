//! The native mailbox and KMS adapters own device mappings and perform all I/O.
#![allow(unsafe_code, reason = "C linkage and synchronous native DDC callbacks")]

use crate::ddc::{self, Bus};
use crate::edid;
use crate::hdr::{self, Sink};
use core::ffi::c_void;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};

#[repr(C)]
pub struct Callbacks {
    context: *mut c_void,
    read: unsafe extern "C" fn(*mut c_void, u32) -> u32,
    write: unsafe extern "C" fn(*mut c_void, u32, u32),
    now: unsafe extern "C" fn(*mut c_void) -> u64,
    delay: unsafe extern "C" fn(*mut c_void, u32),
}

const _: () = {
    assert!(size_of::<Callbacks>() == 40 && align_of::<Callbacks>() == 8);
    assert!(offset_of!(Callbacks, read) == 8 && offset_of!(Callbacks, write) == 16);
    assert!(offset_of!(Callbacks, now) == 24 && offset_of!(Callbacks, delay) == 32);
    assert!(size_of::<Sink>() == 7 && align_of::<Sink>() == 1);
    assert!(offset_of!(Sink, peak) == 4 && offset_of!(Sink, darkest) == 6);
};

impl Bus for Callbacks {
    fn read(&self, register: u32) -> u32 {
        // SAFETY: The live native mapping covers the command and reply registers.
        unsafe { (self.read)(self.context, register) }
    }
    fn write(&self, register: u32, value: u32) {
        // SAFETY: Only aligned DDC register offsets in the mapped controller are used.
        unsafe { (self.write)(self.context, register, value) }
    }
    fn now(&self) -> u64 {
        // SAFETY: The timer and context are valid until this transaction returns.
        unsafe { (self.now)(self.context) }
    }
    fn delay(&self, us: u32) {
        // SAFETY: The native delay object lives through the synchronous wait.
        unsafe { (self.delay)(self.context, us) }
    }
}

/// # Safety
/// Supply live, non-throwing callbacks for the DDC block and monotonic clock.
/// The reply and optional status must be writable and disjoint from the callbacks.
// SAFETY: monitor_controller.hpp borrows the mapping and output for one read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_read_ddc(
    bus: &Callbacks,
    offset: u32,
    clock: u32,
    out: &mut [MaybeUninit<u8>; 32],
    last: Option<&mut MaybeUninit<u32>>,
) -> bool {
    let mut bytes = out.iter_mut();
    let result = ddc::read(bus, offset, clock, |word| {
        for byte in word.to_le_bytes() {
            if let Some(slot) = bytes.next() {
                slot.write(byte);
            }
        }
    });
    let Some((ok, status)) = result else {
        return false;
    };
    if let Some(last) = last {
        last.write(status);
    }
    ok
}

/// # Safety
/// All callbacks must be live, non-throwing and paired with the device and timer
/// until the transaction completes.
// SAFETY: The native adapter keeps the callback context on its stack.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_write_scdc(
    bus: &Callbacks,
    reg: u8,
    value: u8,
    clock: u32,
) -> bool {
    ddc::write(bus, reg, value, clock)
}

// SAFETY: The caller supplies the extension count and either null or an extension header.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_block_count(count: u8, extension: Option<&[u8; 7]>) -> u32 {
    edid::block_count(count, extension)
}

// SAFETY: The brightness code and nit count are integers.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_hdr_nits(code: u8) -> u32 {
    hdr::nits(code)
}

// SAFETY: The adapter lends all nine initialized words of a local packet image.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_hdr_infoframe(peak: u8, image: &mut [u32; 9]) {
    hdr::infoframe(peak, image)
}
