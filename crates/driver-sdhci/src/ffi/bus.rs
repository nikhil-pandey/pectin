//! Synchronous callbacks from native/bus.hpp.
use core::ffi::{CStr, c_char, c_void};
use core::mem::{align_of, offset_of, size_of};

use crate::bus::{self, Capabilities, Health, Port};

#[repr(C)]
pub struct Selection {
    name: *const c_char,
    mhz: u32,
}

#[repr(C)]
pub struct Card {
    context: *mut c_void,
    capabilities: unsafe extern "C" fn(*mut c_void) -> Capabilities,
    time_left: unsafe extern "C" fn(*mut c_void, *const c_char) -> bool,
    select: unsafe extern "C" fn(*mut c_void, u8, u32) -> bool,
    read_control2: unsafe extern "C" fn(*mut c_void) -> u16,
    write_control2: unsafe extern "C" fn(*mut c_void, u16),
    read_control1: unsafe extern "C" fn(*mut c_void) -> u32,
    write_control1: unsafe extern "C" fn(*mut c_void, u32),
    prepare_clock: unsafe extern "C" fn(*mut c_void) -> u32,
    start_clock: unsafe extern "C" fn(*mut c_void, u32, u32) -> bool,
    verify: unsafe extern "C" fn(*mut c_void) -> bool,
    tune_and_verify: unsafe extern "C" fn(*mut c_void, u8, u32) -> bool,
}

const _: () = {
    assert!(size_of::<Capabilities>() == 2 && align_of::<Capabilities>() == 1);
    assert!(offset_of!(Capabilities, access) == 0 && offset_of!(Capabilities, current) == 1);
    assert!(size_of::<Health>() == 16 && align_of::<Health>() == 8);
    assert!(offset_of!(Health, commands) == 0 && offset_of!(Health, failures) == 8);
    assert!(size_of::<Selection>() == 16 && align_of::<Selection>() == 8);
    assert!(offset_of!(Selection, name) == 0 && offset_of!(Selection, mhz) == 8);
    assert!(size_of::<Card>() == 96 && align_of::<Card>() == 8);
    assert!(offset_of!(Card, context) == 0 && offset_of!(Card, capabilities) == 8);
    assert!(offset_of!(Card, time_left) == 16 && offset_of!(Card, select) == 24);
    assert!(offset_of!(Card, read_control2) == 32 && offset_of!(Card, write_control2) == 40);
    assert!(offset_of!(Card, read_control1) == 48 && offset_of!(Card, write_control1) == 56);
    assert!(offset_of!(Card, prepare_clock) == 64 && offset_of!(Card, start_clock) == 72);
    assert!(offset_of!(Card, verify) == 80 && offset_of!(Card, tune_and_verify) == 88);
};

impl Port for Card {
    fn capabilities(&self) -> Capabilities {
        // SAFETY: The paired C++ card stays live and serialized during negotiation.
        unsafe { (self.capabilities)(self.context) }
    }

    fn time_left(&self, stage: &'static CStr) -> bool {
        // SAFETY: The live card receives a static NUL-terminated stage name.
        unsafe { (self.time_left)(self.context, stage.as_ptr()) }
    }

    fn select(&self, mode: u8, limit: u32) -> bool {
        // SAFETY: The paired callback takes the mode and current limit by value.
        unsafe { (self.select)(self.context, mode, limit) }
    }

    fn read_control2(&self) -> u16 {
        // SAFETY: The live card owns the mapped 16-bit Host Control 2.
        unsafe { (self.read_control2)(self.context) }
    }

    fn write_control2(&self, value: u16) {
        // SAFETY: The native mapping stays exclusive across the read and write.
        unsafe { (self.write_control2)(self.context, value) }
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

    fn verify(&self) -> bool {
        // SAFETY: Verification is synchronous and C++ owns the entire read buffer.
        unsafe { (self.verify)(self.context) }
    }

    fn tune_and_verify(&self, mode: u8, limit: u32) -> bool {
        // SAFETY: Tuning uses the live card and native-owned memory as above.
        unsafe { (self.tune_and_verify)(self.context, mode, limit) }
    }
}

// SAFETY: The checked health counters cross by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_sdhci_record(health: Health, ok: bool) -> Health {
    health.record(ok)
}

// SAFETY: The checked counters are a copy of the native card state.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_sdhci_too_fast(health: Health) -> bool {
    health.too_fast()
}

// SAFETY: The native caller passes and receives MHz by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_sdhci_slower(mhz: u32) -> u32 {
    bus::slower(mhz)
}

/// # Safety
/// Lend an immutable callback record paired with a live, serialized card for
/// the entire call. All callbacks must be synchronous and non-throwing.
// SAFETY: native/bus.hpp supplies the record and retains the card and its I/O buffers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_sdhci_negotiate(
    card: &Card,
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
