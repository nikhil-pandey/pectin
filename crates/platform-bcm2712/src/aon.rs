//! Bank 0 of the BCM2712 always-on GPIO controller. The SD rails and ACT
//! LED share the lock owned by the SDHCI and LED mappings. Each native mapping
//! uses MmioRegion's 32-bit volatile accesses and device barriers.
#![allow(unsafe_code, reason = "Borrowed MMIO and XNU simple lock callbacks")]

use core::ffi::c_void;
use core::mem::offset_of;
use core::sync::atomic::{AtomicBool, Ordering};

const DATA: u32 = 0x04;
const DIRECTION: u32 = 0x08;

/// Immutable interface to one mapping. Both native records point at the
/// same lock slot. A static in each Rust driver would create two locks.
#[repr(C)]
pub struct Bank {
    region: *const c_void,
    lock: *mut *mut c_void,
    acquire: unsafe extern "C" fn(*mut c_void),
    release: unsafe extern "C" fn(*mut c_void),
    read: unsafe extern "C" fn(*const c_void, u32) -> u32,
    write: unsafe extern "C" fn(*const c_void, u32, u32),
}

const _: () = {
    assert!(size_of::<Bank>() == 48 && align_of::<Bank>() == 8);
    assert!(offset_of!(Bank, region) == 0 && offset_of!(Bank, lock) == 8);
    assert!(offset_of!(Bank, acquire) == 16 && offset_of!(Bank, release) == 24);
    assert!(offset_of!(Bank, read) == 32 && offset_of!(Bank, write) == 40);
};

/// The power and SDHCI archives borrow one boot-owned record. The SD
/// path reads the two physical levels only after the release store.
#[repr(C)]
pub struct Activity {
    pub bank: *const Bank,
    pub mask: u32,
    pub levels: [u32; 2],
    pub heartbeat: bool,
    pub follows_sd: AtomicBool,
}

const _: () = {
    assert!(size_of::<Activity>() == 24 && align_of::<Activity>() == 8);
    assert!(offset_of!(Activity, bank) == 0 && offset_of!(Activity, mask) == 8);
    assert!(offset_of!(Activity, levels) == 12 && offset_of!(Activity, heartbeat) == 20);
    assert!(offset_of!(Activity, follows_sd) == 21 && size_of::<AtomicBool>() == 1);
};

impl Activity {
    /// # Safety
    /// A published bank and its lock slot must remain mapped and immutable
    /// for every SD request, including nested verification reads.
    pub unsafe fn signal(&self, active: bool) {
        if self.follows_sd.load(Ordering::Acquire) {
            // SAFETY: Startup publishes the board mapping only after it is live.
            let gpio = unsafe { (*self.bank).mapped() };
            gpio.write_data(self.mask, self.levels[usize::from(active)]);
        }
    }
}

impl Bank {
    /// # Safety
    /// Run during serialized board discovery before publishing either
    /// client. Supply the exclusive initialized lock slot and a non-throwing
    /// IOSimpleLock allocator. A non-null lock must live for the driver lifetime.
    pub unsafe fn initialize(&self, allocate: unsafe extern "C" fn() -> *mut c_void) -> bool {
        // SAFETY: Startup is the sole writer, before the LED worker or SD driver.
        let slot = unsafe { &mut *self.lock };
        if slot.is_null() {
            // SAFETY: The caller supplies the XNU allocator with no arguments.
            *slot = unsafe { allocate() };
        }
        !slot.is_null()
    }

    /// # Safety
    /// Keep the mapping at 0x107d517c00 live through this borrow, covering
    /// aligned DATA and IODIR words. Pair it with synchronous, non-throwing
    /// MmioRegion operations and an immutable lock slot. A non-null slot value
    /// must be the shared IOSimpleLock accepted by acquire and release.
    pub unsafe fn mapped(&self) -> Mapped<'_> {
        Mapped(self)
    }
}

pub struct Mapped<'a>(&'a Bank);

impl Mapped<'_> {
    pub fn direction(&self) -> u32 {
        // SAFETY: The live bank covers the 32-bit IODIR register.
        unsafe { (self.0.read)(self.0.region, DIRECTION) }
    }

    pub fn data(&self) -> u32 {
        // SAFETY: The live bank covers the 32-bit DATA register.
        unsafe { (self.0.read)(self.0.region, DATA) }
    }

    pub fn outputs(&self, mask: u32) {
        // On brcmstb GPIO a cleared direction bit selects output.
        self.modify(DIRECTION, mask, 0);
    }

    pub fn write_data(&self, mask: u32, bits: u32) {
        self.modify(DATA, mask, bits);
    }

    fn modify(&self, register: u32, mask: u32, bits: u32) {
        let bank = self.0;
        // SAFETY: The slot is stable after discovery. If LED startup did
        // not allocate a lock, the SD driver is the sole bank writer.
        let lock = unsafe { bank.lock.read() };
        if !lock.is_null() {
            // SAFETY: The non-null shared lock is live throughout the update.
            unsafe { (bank.acquire)(lock) };
        }
        // SAFETY: Only DATA and IODIR reach this method. The read includes
        // dmb ld, and the write issues dmb st before the store and dsb sy after.
        let value = unsafe { (bank.read)(bank.region, register) };
        let next = (value & !mask) | (bits & mask);
        // SAFETY: Use the same register and live mapping as the read.
        unsafe { (bank.write)(bank.region, register, next) };
        if !lock.is_null() {
            // SAFETY: The paired acquisition above covered this register update.
            unsafe { (bank.release)(lock) };
        }
    }
}
