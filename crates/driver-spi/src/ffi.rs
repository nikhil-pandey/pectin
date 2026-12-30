//! Synchronous C++ controller interface from native/ssi.hpp.
#![allow(
    unsafe_code,
    reason = "C linkage, native callbacks and borrowed transfer buffers"
)]

use core::ffi::c_void;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};

use crate::ssi::{self, Bus, Rates, Register, StatusCode, Transfer};

// Only the native adapter constructs this record. Its context and callbacks
// stay paired and are borrowed together for one operation under the bus lock.
#[repr(C)]
pub struct Callbacks {
    context: *mut c_void,
    read: unsafe extern "C" fn(*mut c_void, u32) -> u32,
    write: unsafe extern "C" fn(*mut c_void, u32, u32),
    time: unsafe extern "C" fn(*mut c_void, u64) -> u64,
    wait: unsafe extern "C" fn(*mut c_void, u32, u64),
    select: unsafe extern "C" fn(*mut c_void, bool),
}

const _: () = {
    assert!(size_of::<Rates>() == 12 && align_of::<Rates>() == 4);
    assert!(offset_of!(Rates, source) == 0 && offset_of!(Rates, requested) == 4);
    assert!(offset_of!(Rates, maximum) == 8);
    assert!(size_of::<StatusCode>() == 4 && StatusCode::Failed as u32 == 2);
    assert!(size_of::<Transfer>() == 12 && align_of::<Transfer>() == 4);
    assert!(offset_of!(Transfer, status) == 0 && offset_of!(Transfer, hz) == 4);
    assert!(offset_of!(Transfer, count) == 8);
    assert!(size_of::<Callbacks>() == 48 && align_of::<Callbacks>() == 8);
    assert!(offset_of!(Callbacks, context) == 0 && offset_of!(Callbacks, read) == 8);
    assert!(offset_of!(Callbacks, write) == 16 && offset_of!(Callbacks, time) == 24);
    assert!(offset_of!(Callbacks, wait) == 32 && offset_of!(Callbacks, select) == 40);
};

impl Bus for Callbacks {
    fn read(&self, reg: Register) -> u32 {
        // SAFETY: The live context maps all SSI registers in the enum.
        unsafe { (self.read)(self.context, reg as u32) }
    }

    fn write(&self, reg: Register, value: u32) {
        // SAFETY: The same mapping and bus lock cover synchronous writes.
        unsafe { (self.write)(self.context, reg as u32, value) }
    }

    fn time(&self, delta: u64) -> u64 {
        // SAFETY: The native clock remains live across waits.
        unsafe { (self.time)(self.context, delta) }
    }

    fn wait(&self, mask: u32, remaining: u64) {
        // SAFETY: The driver owns interrupt synchronization. No buffer or
        // context reference escapes to the interrupt handler.
        unsafe { (self.wait)(self.context, mask, remaining) }
    }

    fn select(&self, on: bool) {
        // SAFETY: The locked native context owns the chip select pin.
        unsafe { (self.select)(self.context, on) }
    }
}

/// # Safety
/// Supply the live, paired context and non-throwing callbacks from ssi.hpp.
/// For this call each nonempty, non-null buffer must span its declared length in
/// one allocation. TX is initialized and immutable. RX is exclusively writable,
/// disjoint from TX and the callbacks, and may be uninitialized.
// SAFETY: ssi.hpp lends the locked controller, request and separate reply.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_spi_exchange(
    bus: &Callbacks,
    rates: Rates,
    mode: u32,
    cs: u32,
    tx: *const u8,
    rx: *mut MaybeUninit<u8>,
    count: u32,
) -> Transfer {
    if count == 0 || tx.is_null() || rx.is_null() {
        return Transfer::FAILED;
    }
    // SAFETY: Non-null request bytes as above. A u32 length fits isize on the 64-bit ABI.
    let tx = unsafe { core::slice::from_raw_parts(tx, count as usize) };
    // SAFETY: Exclusive non-null reply storage, with the same length bound.
    let rx = unsafe { core::slice::from_raw_parts_mut(rx, count as usize) };
    ssi::exchange(bus, rates, mode, cs, tx, rx)
}
