//! Synchronous C++ controller interface from native/transaction.hpp.
#![allow(
    unsafe_code,
    reason = "C linkage, native callbacks and borrowed transfer buffers"
)]

use core::ffi::c_void;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};

use crate::timing::{self, Timing};
use crate::transaction::{self, Bus, Register, Result};

// Only the native adapter constructs this record. Its context and callbacks
// stay paired and are borrowed together for one operation under the bus lock.
#[repr(C)]
pub struct Callbacks {
    context: *mut c_void,
    read: unsafe extern "C" fn(*mut c_void, u32) -> u32,
    write: unsafe extern "C" fn(*mut c_void, u32, u32),
    time: unsafe extern "C" fn(*mut c_void, u64) -> u64,
    wait: unsafe extern "C" fn(*mut c_void, u32, u64),
    timing: extern "C" fn(u32, bool) -> Timing,
}

const _: () = {
    assert!(size_of::<Callbacks>() == 48 && align_of::<Callbacks>() == 8);
    assert!(offset_of!(Callbacks, context) == 0 && offset_of!(Callbacks, read) == 8);
    assert!(offset_of!(Callbacks, write) == 16 && offset_of!(Callbacks, time) == 24);
    assert!(offset_of!(Callbacks, wait) == 32 && offset_of!(Callbacks, timing) == 40);
    assert!(size_of::<Result>() == 4 && Result::Failed as i32 == 2);
    assert!(size_of::<Timing>() == 16 && align_of::<Timing>() == 4);
    assert!(offset_of!(Timing, hcnt) == 0 && offset_of!(Timing, lcnt) == 4);
    assert!(offset_of!(Timing, spklen) == 8 && offset_of!(Timing, sda_hold) == 12);
};

// SAFETY: designware.hpp passes scalar inputs and receives the checked layout by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_i2c_timing(clock: u32, fast: bool) -> Timing {
    timing::compute(clock, fast)
}

impl Bus for Callbacks {
    fn read(&self, reg: Register) -> u32 {
        // SAFETY: The live context maps all I²C registers in the enum.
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

    fn timing(&self, clock: u32, fast: bool) -> Timing {
        (self.timing)(clock, fast)
    }
}

/// # Safety
/// Supply the live, paired context and non-throwing callbacks from transaction.hpp.
/// For this call each nonempty, non-null buffer must span its declared length in
/// one allocation. TX is initialized and immutable. RX is exclusively writable,
/// disjoint from TX and the callbacks, and may be uninitialized.
// SAFETY: transaction.hpp lends the locked controller, request and separate reply.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_i2c_transfer(
    bus: &Callbacks,
    clock: u32,
    rate: u32,
    address: u32,
    tx: *const u8,
    writes: u32,
    rx: *mut MaybeUninit<u8>,
    reads: u32,
) -> Result {
    if (writes != 0 && tx.is_null()) || (reads != 0 && rx.is_null()) {
        return Result::Failed;
    }
    let tx = if writes == 0 {
        &[]
    } else {
        // SAFETY: Non-null request bytes as above. A u32 length fits isize on the 64-bit ABI.
        unsafe { core::slice::from_raw_parts(tx, writes as usize) }
    };
    let rx = if reads == 0 {
        &mut []
    } else {
        // SAFETY: Exclusive non-null reply storage, with the same length bound.
        unsafe { core::slice::from_raw_parts_mut(rx, reads as usize) }
    };
    transaction::transfer(bus, clock, rate, address, tx, rx)
}
