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
    control: unsafe extern "C" fn(*mut c_void, u8),
    high_speed: unsafe extern "C" fn(*mut c_void),
    clock: unsafe extern "C" fn(*mut c_void, u32) -> bool,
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
    assert!(size_of::<Card>() == 72 && align_of::<Card>() == 8);
    assert!(offset_of!(Card, context) == 0 && offset_of!(Card, capabilities) == 8);
    assert!(offset_of!(Card, time_left) == 16 && offset_of!(Card, select) == 24);
    assert!(offset_of!(Card, control) == 32 && offset_of!(Card, high_speed) == 40);
    assert!(offset_of!(Card, clock) == 48 && offset_of!(Card, verify) == 56);
    assert!(offset_of!(Card, tune_and_verify) == 64);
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

    fn control(&self, mode: u8) {
        // SAFETY: The paired card owns its mapped Host Control register.
        unsafe { (self.control)(self.context, mode) }
    }

    fn high_speed(&self) {
        // SAFETY: Native code owns the same live register mapping.
        unsafe { (self.high_speed)(self.context) }
    }

    fn clock(&self, mhz: u32) -> bool {
        // SAFETY: The live card callback accepts the requested frequency by value.
        unsafe { (self.clock)(self.context, mhz) }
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

// SAFETY: native/bus.hpp passes CMD6 group 4 by value.
#[cfg(not(target_os = "none"))]
#[unsafe(no_mangle)]
pub extern "C" fn pectin_sdhci_limit(current: u8) -> u32 {
    bus::limit(current)
}

// SAFETY: Only the two register values cross the ABI.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_sdhci_host_control(old: u16, mode: u8) -> u16 {
    bus::host_control(old, mode)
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
) -> Selection {
    let (name, mhz) = bus::negotiate(card, low_voltage, requested);
    Selection {
        name: name.map_or(core::ptr::null(), CStr::as_ptr),
        mhz,
    }
}
