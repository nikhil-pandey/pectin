//! The native mailbox and KMS adapters own device mappings and perform all I/O.
#![allow(unsafe_code, reason = "C linkage and synchronous native DDC callbacks")]

use crate::ddc::discovery::{self, Extensions, Failure, Record};
use crate::ddc::{self, Bus, Reply};
use crate::edid;
use crate::hdr::{self, Sink};
use crate::modes::edid::EdidMode;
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
    assert!(size_of::<Reply>() == 1 && align_of::<Reply>() == 1);
    assert!(Reply::NoAnswer as u8 == 0 && Reply::Edid as u8 == 1);
    assert!(Reply::NotEdid as u8 == 2 && Reply::Unavailable as u8 == 3);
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
/// Lend a preselected clock or pass null for a hardware probe. The reply and
/// optional status must be writable and disjoint from each other and the inputs.
// SAFETY: monitor_controller.hpp borrows the mapping and output for one read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_read_ddc(
    bus: &Callbacks,
    offset: u32,
    clock: Option<&u32>,
    out: &mut [MaybeUninit<u8>; 32],
    last: Option<&mut MaybeUninit<u32>>,
) -> Reply {
    ddc::probe(bus, offset, clock.copied(), out, last)
}

/// # Safety
/// All callbacks must be live, non-throwing and paired with the device and timer
/// until the transaction completes. Lend a preselected clock or pass null.
// SAFETY: The native adapter keeps the callback context on its stack.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_write_scdc(
    bus: &Callbacks,
    reg: u8,
    value: u8,
    clock: Option<&u32>,
) -> bool {
    ddc::write(bus, reg, value, clock.copied())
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

#[repr(C)]
struct Discovery<'a> {
    ports: [Option<&'a Callbacks>; 2],
    sleep: extern "C" fn(u32),
    unstable: extern "C" fn(u32, u32, bool),
    recovered: extern "C" fn(u32, u32, u32, u32, u64),
    failed: extern "C" fn(u32, u32, u32, u64, &Failure),
}

const _: () = {
    assert!(size_of::<Discovery>() == 48 && align_of::<Discovery>() == 8);
    assert!(offset_of!(Discovery, ports) == 0 && offset_of!(Discovery, sleep) == 16);
    assert!(offset_of!(Discovery, unstable) == 24 && offset_of!(Discovery, recovered) == 32);
    assert!(offset_of!(Discovery, failed) == 40);
    assert!(size_of::<Failure>() == 28 && align_of::<Failure>() == 4);
    assert!(offset_of!(Failure, control) == 0 && offset_of!(Failure, format) == 4);
    assert!(offset_of!(Failure, enable) == 8 && offset_of!(Failure, status) == 12);
    assert!(offset_of!(Failure, header) == 16 && offset_of!(Failure, read) == 24);
    assert!(offset_of!(Failure, changed) == 25);
};

impl discovery::Effects for Discovery<'_> {
    fn sleep(&self, ms: u32) {
        (self.sleep)(ms);
    }
    fn unstable(&self, port: u32, attempt: u32, changed: bool) {
        (self.unstable)(port, attempt, changed);
    }
    fn recovered(&self, port: u32, attempt: u32, limit: u32, length: u32, ms: u64) {
        (self.recovered)(port, attempt, limit, length, ms);
    }
    fn failed(&self, port: u32, attempts: u32, limit: u32, ms: u64, failure: &Failure) {
        (self.failed)(port, attempts, limit, ms, failure);
    }
}

/// # Safety
/// Lend mapped controllers or null and non-throwing effects through all
/// synchronous waits. Keep each output disjoint, writable and pre-cleared
/// except the optional port, which is only initialized on agreement.
// SAFETY: The display owner serializes probing and retains its mappings.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_discover(
    io: &Discovery<'_>,
    output: &mut Record,
    length: &mut u32,
    port: Option<&mut MaybeUninit<u32>>,
    attempts: Option<&mut u32>,
) -> bool {
    discovery::discover(io.ports, io, output, attempts, |index, bytes| {
        *length = bytes;
        if let Some(slot) = port {
            slot.write(index);
        }
    })
}

/// # Safety
/// Keep the mapping live and callbacks synchronous and non-throwing. Lend
/// exclusive cache bytes 256..512 and a separate initialized monitor record.
// SAFETY: The controller owner allocates four blocks before requesting more.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_edid_more(
    bus: &Callbacks,
    port: u32,
    count: u32,
    cache: &mut Extensions,
    mode: &mut EdidMode,
    report: extern "C" fn(u32, u32, u8, u32),
) {
    discovery::more(bus, count, cache, mode, |index, kind, status| {
        report(port, index, kind, status);
    });
}
