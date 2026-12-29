//! Synchronous callbacks from native/bus.hpp.
use core::ffi::{CStr, c_char, c_void};
use core::mem::{align_of, offset_of, size_of};

use super::command::Callbacks;
use super::retry::{Ops, Transfer};
use crate::bus::{self, Capabilities, Health, Port, SwitchStatus, Tuning};
use crate::command::Host;

#[repr(C)]
pub struct Selection {
    name: *const c_char,
    mhz: u32,
}

#[repr(C)]
pub struct Tuner<'a> {
    context: *mut c_void,
    commands: &'a Callbacks,
    read_control2: unsafe extern "C" fn(*mut c_void) -> u16,
    write_control2: unsafe extern "C" fn(*mut c_void, u16),
    deadline: unsafe extern "C" fn(*mut c_void, u64) -> u64,
    expired: unsafe extern "C" fn(*mut c_void, u64) -> bool,
}

#[repr(C)]
pub struct Card<'a> {
    context: *mut c_void,
    tuner: &'a Tuner<'a>,
    status: *const [u8; 64],
    log_capabilities: unsafe extern "C" fn(*mut c_void, Capabilities),
    time_left: unsafe extern "C" fn(*mut c_void, *const c_char) -> bool,
    read_control1: unsafe extern "C" fn(*mut c_void) -> u32,
    write_control1: unsafe extern "C" fn(*mut c_void, u32),
    prepare_clock: unsafe extern "C" fn(*mut c_void) -> u32,
    start_clock: unsafe extern "C" fn(*mut c_void, u32, u32) -> bool,
    retry: &'a Ops<'a>,
    blocks: unsafe extern "C" fn(*mut c_void) -> u64,
    reader: unsafe extern "C" fn(*mut c_void, u32) -> *mut c_void,
    snapshot: unsafe extern "C" fn(*mut c_void, u32),
    matches: unsafe extern "C" fn(*mut c_void, u32) -> bool,
    log_tuning: unsafe extern "C" fn(*mut c_void, u8, u32, Tuning, bool),
}

const _: () = {
    assert!(size_of::<Capabilities>() == 2 && align_of::<Capabilities>() == 1);
    assert!(offset_of!(Capabilities, access) == 0 && offset_of!(Capabilities, current) == 1);
    assert!(size_of::<Health>() == 16 && align_of::<Health>() == 8);
    assert!(offset_of!(Health, commands) == 0 && offset_of!(Health, failures) == 8);
    assert!(size_of::<Selection>() == 16 && align_of::<Selection>() == 8);
    assert!(offset_of!(Selection, name) == 0 && offset_of!(Selection, mhz) == 8);
    assert!(size_of::<Tuning>() == 8 && align_of::<Tuning>() == 4);
    assert!(offset_of!(Tuning, loops) == 0 && offset_of!(Tuning, tuned) == 4);
    assert!(size_of::<Tuner>() == 48 && align_of::<Tuner>() == 8);
    assert!(offset_of!(Tuner, context) == 0 && offset_of!(Tuner, commands) == 8);
    assert!(offset_of!(Tuner, read_control2) == 16 && offset_of!(Tuner, write_control2) == 24);
    assert!(offset_of!(Tuner, deadline) == 32 && offset_of!(Tuner, expired) == 40);
    assert!(size_of::<Card>() == 120 && align_of::<Card>() == 8);
    assert!(offset_of!(Card, context) == 0 && offset_of!(Card, tuner) == 8);
    assert!(offset_of!(Card, status) == 16 && offset_of!(Card, log_capabilities) == 24);
    assert!(offset_of!(Card, time_left) == 32 && offset_of!(Card, read_control1) == 40);
    assert!(offset_of!(Card, write_control1) == 48 && offset_of!(Card, prepare_clock) == 56);
    assert!(offset_of!(Card, start_clock) == 64 && offset_of!(Card, retry) == 72);
    assert!(offset_of!(Card, blocks) == 80 && offset_of!(Card, reader) == 88);
    assert!(offset_of!(Card, snapshot) == 96 && offset_of!(Card, matches) == 104);
    assert!(offset_of!(Card, log_tuning) == 112);
};

impl bus::Tuner for Tuner<'_> {
    fn commands(&self) -> &impl Host {
        self.commands
    }

    fn read_control2(&self) -> u16 {
        // SAFETY: The live card owns the mapped 16-bit Host Control 2.
        unsafe { (self.read_control2)(self.context) }
    }

    fn write_control2(&self, value: u16) {
        // SAFETY: The native mapping stays exclusive across the read and write.
        unsafe { (self.write_control2)(self.context, value) }
    }

    fn deadline(&self, us: u64) -> u64 {
        // SAFETY: The native timer returns a tick count by value.
        unsafe { (self.deadline)(self.context, us) }
    }

    fn expired(&self, end: u64) -> bool {
        // SAFETY: The same live timer compares the saved tick count.
        unsafe { (self.expired)(self.context, end) }
    }
}

impl Port for Card<'_> {
    fn tuner(&self) -> &impl bus::Tuner {
        self.tuner
    }

    fn switch_status(&self) -> SwitchStatus {
        // SAFETY: A successful CMD6 filled the native 64-byte buffer and ran
        // the PIO barrier. Copy the fields before the next command can write.
        SwitchStatus::decode(unsafe { &*self.status })
    }

    fn log_capabilities(&self, caps: Capabilities) {
        // SAFETY: The paired card logs a copy of the two capability bytes.
        unsafe { (self.log_capabilities)(self.context, caps) }
    }

    fn time_left(&self, stage: &'static CStr) -> bool {
        // SAFETY: The live card receives a static NUL-terminated stage name.
        unsafe { (self.time_left)(self.context, stage.as_ptr()) }
    }

    fn read_control1(&self) -> u32 {
        // SAFETY: The paired mapping supports this complete 32-bit register read.
        unsafe { (self.read_control1)(self.context) }
    }

    fn write_control1(&self, value: u32) {
        // SAFETY: The native owner writes back the same 32-bit register.
        unsafe { (self.write_control1)(self.context, value) }
    }

    fn prepare_clock(&self) -> u32 {
        // SAFETY: The live controller owns pin timing and returns the source Hz.
        unsafe { (self.prepare_clock)(self.context) }
    }

    fn start_clock(&self, target_hz: u32, control: u32) -> bool {
        // SAFETY: The same gated controller polls its own clock synchronously.
        unsafe { (self.start_clock)(self.context, target_hz, control) }
    }

    fn blocks(&self) -> u64 {
        // SAFETY: The locked slot reports its current sector count by value.
        unsafe { (self.blocks)(self.context) }
    }

    fn reader(&self, blocks: u32) -> impl crate::retry::Port + '_ {
        Transfer {
            ops: self.retry,
            tuner: self.tuner,
            // SAFETY: The card retains this request through all retries.
            // Nested negotiations use a different card and command table.
            context: unsafe { (self.reader)(self.context, blocks) },
        }
    }

    fn snapshot(&self, bytes: u32) {
        // SAFETY: A completed read initialized the prefix. The card owns
        // a separate region of the bounce buffer for the native copy.
        unsafe { (self.snapshot)(self.context, bytes) }
    }

    fn matches(&self, bytes: u32) -> bool {
        // SAFETY: The second complete read initialized the same prefix.
        // No reference to either region lives across a controller operation.
        unsafe { (self.matches)(self.context, bytes) }
    }

    fn log_tuning(&self, mode: u8, limit: u32, result: Tuning, verified: bool) {
        // SAFETY: The live card logs these results by value and owns its MMIO.
        unsafe { (self.log_tuning)(self.context, mode, limit, result, verified) }
    }
}

/// # Safety
/// Lend immutable callback tables paired with a live, serialized card for the
/// entire call. All callbacks must be synchronous and non-throwing. Each CMD6
/// receive must fill the same 64-byte status buffer, exclusively during PIO.
/// Retain four CMD12 reply words, a transfer request and the controller's
/// bounce buffer with space for a 2 KiB snapshot at byte 4096. A reentrant
/// negotiation needs independent request and reply storage. Each verification
/// read must meet the same buffer and descriptor rules as pectin_sdhci_retry.
// SAFETY: native/bus.hpp supplies the record and retains the card and its I/O buffers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_sdhci_negotiate(
    card: &Card<'_>,
    low_voltage: bool,
    requested: i32,
    speed_limit: u32,
) -> Selection {
    let (name, mhz) = bus::negotiate(card, low_voltage, requested, speed_limit);
    Selection {
        name: name.map_or(core::ptr::null(), CStr::as_ptr),
        mhz,
    }
}
