//! Property channel preparation and IRQ registration from vc_mailbox.cpp
//! at a5fffc73. The boot thread prepares the channel before starting clocks.

use super::{CONFIG, Channel, DMA_PHYSICAL, Object, kpi_IOSimpleLockLock, kpi_IOSimpleLockUnlock};
use crate::channel::DMA_BYTES;
use core::ffi::c_char;
use core::ptr;
use core::sync::atomic::Ordering;

// bcm2712-rpi-5-b.dtb. The low-RAM arena at 0x06000000 is above the EEPROM
// image (<0x05000000), below the optional initramfs (0x08000000) and outside
// XNU RAM (0x40000000 and above).
const REGISTERS: u64 = 0x107c_013880;
const INTID: u32 = 65; // BCM2712 GIC SPI 33
const _: () = assert!(DMA_PHYSICAL == 0x0600_0000 && DMA_BYTES == 4096);

type Handler = unsafe extern "C" fn(Object, Object, Object, i32);

// SAFETY: XNU 26B131 signatures from kernel/runtime/darwin_abi.hpp.
unsafe extern "C" {
    fn kpi_IOLockAlloc() -> Object;
    fn kpi_IOLockFree(lock: Object);
    fn kpi_ml_io_map(start: u64, length: u64) -> usize;
    fn kpi_IOSimpleLockAlloc() -> Object;
    fn kpi_IOBSDRegistryEntryForDeviceTree(path: *const c_char) -> Object;
    fn kpi_OSMetaClassBase_metaCast(entry: Object, name: *const c_char) -> Object;
    fn kpi_OSObject_release(entry: Object);
    fn kpi_IOService_registerInterrupt(
        service: Object,
        index: i32,
        target: Object,
        handler: Handler,
        context: Object,
    ) -> i32;
    fn kpi_IOService_enableInterrupt(service: Object, index: i32) -> i32;
    fn kpi_IOService_unregisterInterrupt(service: Object, index: i32) -> i32;
    fn kpi_thread_wakeup_prim(event: Object, one_thread: bool, result: i32) -> i32;
}

impl Channel {
    /// Map the mailbox and its DMA frame without changing clock policy.
    ///
    /// # Safety
    /// Serialize startup attempts until ready. Keep both windows mapped
    /// and the channel at its permanent address after successful setup.
    pub unsafe fn prepare(&self) -> bool {
        if self.ready() {
            return true;
        }
        // SAFETY: The startup thread alone may install these fields until
        // readiness is published. Keep successful mappings even if the
        // second map fails. Only the new lock is released in that case.
        unsafe {
            let lock = kpi_IOLockAlloc();
            *self.lock.get() = lock;
            if lock.is_null() {
                return false;
            }
            let map = |start, length| kpi_ml_io_map(start, length);
            if !(*self.registers.get()).map(REGISTERS, 0x1000, map)
                || !(*self.dma.get()).map(u64::from(DMA_PHYSICAL), DMA_BYTES, map)
            {
                let message = c"[pectin:mailbox] failed to map VideoCore mailbox MMIO/DMA\n";
                #[cfg(target_os = "none")]
                pectin_kernel_iokit::log_words(message, &[]);
                #[cfg(not(target_os = "none"))]
                super::kpi_IOLog(message.as_ptr());
                kpi_IOLockFree(lock);
                *self.lock.get() = ptr::null_mut();
                return false;
            }
        }
        self.ready.store(true, Ordering::Release);
        true
    }

    /// # Safety
    /// Call from serialized governor startup after the initial probe.
    /// The channel, mappings and registered IRQ context must stay live.
    pub unsafe fn enable_interrupts(&'static self) {
        if self.irq_enabled.load(Ordering::Acquire) {
            return;
        }
        // SAFETY: Publish the permanent lock before registration. The nub
        // remains retained after a successful cast, including on later
        // failure. Registration uses the same IOService as its target.
        unsafe {
            let lock = kpi_IOSimpleLockAlloc();
            self.irq_lock.store(lock, Ordering::Release);
            if lock.is_null() {
                return;
            }
            let entry = kpi_IOBSDRegistryEntryForDeviceTree(c"/arm-io/mailbox".as_ptr());
            if entry.is_null() {
                return;
            }
            let nub = kpi_OSMetaClassBase_metaCast(entry, c"IOService".as_ptr());
            if nub.is_null() {
                kpi_OSObject_release(entry);
                return;
            }
            let context = ptr::from_ref(self).cast_mut().cast();
            if kpi_IOService_registerInterrupt(nub, 0, nub, interrupt, context) != 0 {
                return;
            }
            if kpi_IOService_enableInterrupt(nub, 0) != 0 || !relay() {
                kpi_IOService_unregisterInterrupt(nub, 0);
                return;
            }
            self.registers().write_shared_device32(CONFIG, 0);
            self.irq_enabled.store(true, Ordering::Release);
            let message = c"[pectin:mbox] VideoCore mailbox interrupt enabled (GIC INTID=%u)\n";
            #[cfg(target_os = "none")]
            pectin_kernel_iokit::log_words(message, &[u64::from(INTID)]);
            #[cfg(not(target_os = "none"))]
            super::kpi_IOLog(message.as_ptr(), INTID);
        }
    }
}

#[cfg(target_arch = "aarch64")]
unsafe fn relay() -> bool {
    let mut result = 0x7777_0008u64;
    // SAFETY: The existing EL2 relay takes the GIC INTID and enable word
    // in x1/x2, returns the status in x0 and preserves all other registers.
    unsafe {
        core::arch::asm!("hvc #0", inout("x0") result, in("x1") u64::from(INTID), in("x2") 1u64, options(nostack));
    }
    result == 0
}

#[cfg(not(target_arch = "aarch64"))]
unsafe fn relay() -> bool {
    unreachable!("Mailbox IRQ relay requires ARM64")
}

unsafe extern "C" fn interrupt(_: Object, context: Object, _: Object, _: i32) {
    // SAFETY: The registered context identifies the original permanent
    // channel. Disable the IRQ and wake all waiters under the same simple
    // lock used between the status recheck and wait enrollment.
    unsafe {
        let channel = &*context.cast::<Channel>();
        let lock = channel.irq_lock.load(Ordering::Acquire);
        if lock.is_null() {
            return;
        }
        kpi_IOSimpleLockLock(lock);
        channel.registers().write_shared_device32(CONFIG, 0);
        kpi_thread_wakeup_prim(channel.event.get().cast(), false, 0);
        kpi_IOSimpleLockUnlock(lock);
    }
}
