//! Native lock, GEM register and timer operations for the BCM54213PE.

use crate::gem;
use core::ffi::c_void;
use core::mem::offset_of;

type Context = *mut c_void;

#[repr(C)]
struct Mdio {
    context: Context,
    lock: unsafe extern "C" fn(Context),
    unlock: unsafe extern "C" fn(Context),
    read: unsafe extern "C" fn(Context, u32) -> u32,
    write: unsafe extern "C" fn(Context, u32, u32),
    delay: unsafe extern "C" fn(Context, u32),
}

const _: () = {
    assert!(size_of::<Mdio>() == 48 && align_of::<Mdio>() == 8);
    assert!(offset_of!(Mdio, context) == 0 && offset_of!(Mdio, lock) == 8);
    assert!(offset_of!(Mdio, unlock) == 16 && offset_of!(Mdio, read) == 24);
    assert!(offset_of!(Mdio, write) == 32 && offset_of!(Mdio, delay) == 40);
};

impl gem::Mdio for Mdio {
    fn lock(&self) {
        // SAFETY: The native MDIO lock is live and the caller does not hold it.
        unsafe { (self.lock)(self.context) }
    }

    fn unlock(&self) {
        // SAFETY: The same synchronous transaction acquired this lock once.
        unsafe { (self.unlock)(self.context) }
    }

    fn read(&self, offset: u32) -> u32 {
        // SAFETY: The driver maps both GEM registers for the full transaction.
        unsafe { (self.read)(self.context, offset) }
    }

    fn write(&self, offset: u32, value: u32) {
        // SAFETY: The management register is mapped and protected by the lock.
        unsafe { (self.write)(self.context, offset, value) }
    }

    fn delay(&self, us: u32) {
        // SAFETY: Native code provides the synchronous microsecond timer.
        unsafe { (self.delay)(self.context, us) }
    }
}

/// # Safety
/// Supply a live GEM, timer and MDIO lock to the synchronous callbacks.
/// The caller must be able to acquire the lock without reentry.
// SAFETY: The native owner lends an immutable callback table until return.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ethernet_access(
    bus: &Mdio,
    operation: u32,
    phy: u32,
    reg: u32,
    data: u16,
) -> i32 {
    gem::access(bus, operation, phy, reg, data)
}
