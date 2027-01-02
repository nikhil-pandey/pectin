//! BCM2712 register, DMA, wait and failure paths from vc_mailbox.cpp at cea01a68.
#![allow(
    unsafe_code,
    reason = "Shared XNU locks and volatile VideoCore property DMA"
)]

mod setup;

use crate::transport;
use core::cell::UnsafeCell;
use core::ffi::{CStr, c_void};
use core::mem::offset_of;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};
use pectin_kernel_iokit::{Mapping, delay_us};

type Object = *mut c_void;

const READ: usize = 0;
const STATUS: usize = 0x18;
const CONFIG: usize = 0x1c;
const WRITE: usize = 0x20;
const IRQ_DATA: u32 = 1;
const DMA_PHYSICAL: u32 = 0x0600_0000;

// SAFETY: XNU 26B131 signatures from kernel/runtime/darwin_abi.hpp.
unsafe extern "C" {
    fn kpi_IOLockLock(lock: Object);
    fn kpi_IOLockUnlock(lock: Object);
    fn kpi_IOSimpleLockLock(lock: Object);
    fn kpi_IOSimpleLockUnlock(lock: Object);
    fn kpi_ml_set_interrupts_enabled(enable: bool) -> bool;
    fn kpi_clock_get_uptime(absolute: *mut u64);
    fn kpi_absolutetime_to_nanoseconds(absolute: u64, ns: *mut u64);
    fn kpi_nanoseconds_to_absolutetime(ns: u64, absolute: *mut u64);
    fn kpi_mach_absolute_time() -> u64;
    fn kpi_assert_wait_deadline(event: Object, mode: u32, deadline: u64) -> i32;
    fn kpi_thread_block(continuation: Option<unsafe extern "C" fn(Object, i32)>) -> i32;
    #[cfg(not(target_os = "none"))]
    fn kpi_IOLog(format: *const core::ffi::c_char, ...);
}

/// The boot thread initializes this record. Native clients hold opaque pointers.
/// Clients may already hold the channel while the mappings or interrupt
/// lock are being installed. Only read them after their release stores.
#[repr(C)]
pub struct Channel {
    ready: AtomicBool,
    hevc_claimed: AtomicBool,
    irq_enabled: AtomicBool,
    thermal_throttled: AtomicBool,
    lock: UnsafeCell<Object>,
    registers: UnsafeCell<Mapping>,
    dma: UnsafeCell<Mapping>,
    irq_lock: AtomicPtr<c_void>,
    event: UnsafeCell<u32>,
    owed: UnsafeCell<u32>,
    failures: UnsafeCell<u32>,
    revision: AtomicU32,
}

const _: () = {
    assert!(size_of::<Channel>() == 72 && align_of::<Channel>() == 8);
    assert!(offset_of!(Channel, ready) == 0 && offset_of!(Channel, hevc_claimed) == 1);
    assert!(offset_of!(Channel, irq_enabled) == 2 && offset_of!(Channel, lock) == 8);
    assert!(offset_of!(Channel, thermal_throttled) == 3 && offset_of!(Channel, revision) == 68);
    assert!(offset_of!(Channel, registers) == 16 && offset_of!(Channel, dma) == 32);
    assert!(offset_of!(Channel, irq_lock) == 48 && offset_of!(Channel, event) == 56);
    assert!(offset_of!(Channel, owed) == 60 && offset_of!(Channel, failures) == 64);
};

pub(super) struct Guard {
    lock: Object,
    pub claimed: bool,
}

impl Drop for Guard {
    fn drop(&mut self) {
        // SAFETY: The synchronous operation ends on the acquiring thread.
        unsafe { kpi_IOLockUnlock(self.lock) }
    }
}

impl Channel {
    /// Initial storage for the one boot-lifetime channel. Only unsafe
    /// startup can attach the physical mailbox and its DMA arena.
    pub const fn unprepared() -> Self {
        Self {
            ready: AtomicBool::new(false),
            hevc_claimed: AtomicBool::new(false),
            irq_enabled: AtomicBool::new(false),
            thermal_throttled: AtomicBool::new(false),
            lock: UnsafeCell::new(core::ptr::null_mut()),
            registers: UnsafeCell::new(Mapping::EMPTY),
            dma: UnsafeCell::new(Mapping::EMPTY),
            irq_lock: AtomicPtr::new(core::ptr::null_mut()),
            event: UnsafeCell::new(0),
            owed: UnsafeCell::new(0),
            failures: UnsafeCell::new(0),
            revision: AtomicU32::new(0),
        }
    }

    /// Only serialized board discovery may write through this pointer,
    /// before any readers can observe the cached revision.
    pub fn revision_slot(&self) -> *mut u32 {
        self.revision.as_ptr()
    }

    pub fn revision(&self) -> u32 {
        self.revision.load(Ordering::Acquire)
    }

    pub fn thermal_throttled(&self) -> &AtomicBool {
        &self.thermal_throttled
    }

    /// Serialize the first claim with generic setters. As in the original
    /// driver, even a failed clock vote leaves both clocks reserved.
    pub fn claim_decoder(&self) -> bool {
        if !self.ready() {
            return false;
        }
        let guard = self.acquire();
        self.hevc_claimed.store(true, Ordering::Release);
        !guard.claimed
    }

    pub fn decoder_claimed(&self) -> bool {
        self.hevc_claimed.load(Ordering::Acquire)
    }

    pub fn ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }

    pub(super) fn acquire(&self) -> Guard {
        // SAFETY: All unlocked requests checked readiness. The boot thread
        // publishes the permanent lock and mappings before that flag.
        unsafe {
            let lock = *self.lock.get();
            kpi_IOLockLock(lock);
            Guard {
                lock,
                claimed: self.hevc_claimed.load(Ordering::Relaxed),
            }
        }
    }

    fn registers(&self) -> &Mapping {
        // SAFETY: The mapping is immutable once ready. A transfer has
        // already established readiness and holds the same IOLock.
        unsafe { &*self.registers.get() }
    }

    fn frame(&self) -> *mut u32 {
        // SAFETY: The boot thread maps the complete, word-aligned 4 KiB
        // DMA arena before publication and never remaps it afterward.
        unsafe { (*self.dma.get()).raw().cast() }
    }

    pub(super) fn publish(&self, words: &[u32]) -> u32 {
        let destination = self.frame();
        for (index, &word) in words.iter().enumerate() {
            // SAFETY: Only a checked frame of at most 1024 words or the
            // 16-word clearing frame reaches this loop under the IOLock.
            unsafe { destination.add(index).write_volatile(word) };
        }
        barrier();
        DMA_PHYSICAL
    }
}

fn barrier() {
    #[cfg(target_arch = "aarch64")]
    // SAFETY: Complete the whole frame before notifying the firmware or
    // reading a reply. Retain the compiler memory clobber of the C++ DSB.
    unsafe {
        core::arch::asm!("dsb sy", options(nostack, preserves_flags));
    }
}

// Only exchange_locked constructs this view under the mailbox IOLock.
pub(super) struct Transfer<'a> {
    pub channel: &'a Channel,
    pub words: &'a mut [u32],
}

impl transport::Transfer for Transfer<'_> {
    fn now(&self) -> u64 {
        let (mut absolute, mut ns) = (0, 0);
        // SAFETY: XNU writes both local outputs synchronously.
        unsafe {
            kpi_clock_get_uptime(&mut absolute);
            kpi_absolutetime_to_nanoseconds(absolute, &mut ns);
        }
        ns / 1000
    }

    fn status(&self) -> u32 {
        // SAFETY: The status word is aligned and inside the live page.
        unsafe { self.channel.registers().read32(STATUS) }
    }

    fn read(&self) -> u32 {
        // SAFETY: Only the mailbox owner can consume the read FIFO.
        unsafe { self.channel.registers().read32(READ) }
    }

    fn write(&mut self, message: u32) {
        // SAFETY: Only this caller writes to the aligned FIFO port. The
        // complete DMA frame was published before issuing the command.
        unsafe { self.channel.registers().write32(WRITE, message) }
    }

    fn delay(&self) {
        delay_us(1)
    }

    fn wait(&self, deadline: u64) {
        let c = self.channel;
        if !c.irq_enabled.load(Ordering::Acquire) {
            return self.delay();
        }
        let lock = c.irq_lock.load(Ordering::Acquire);
        if lock.is_null() {
            return self.delay();
        }
        let now = self.now();
        if now >= deadline {
            return;
        }
        let (mut delta, mut result) = (0, 0);
        // SAFETY: The wait channel has boot lifetime. Mask local interrupts
        // before taking the ISR lock. Arm and recheck under that lock to
        // avoid missing data between sampling and enrollment. The handler
        // and this waiter are the only writers of the aligned config word.
        unsafe {
            kpi_nanoseconds_to_absolutetime((deadline - now).wrapping_mul(1000), &mut delta);
            let absolute = kpi_mach_absolute_time().wrapping_add(delta);
            let previous = kpi_ml_set_interrupts_enabled(false);
            kpi_IOSimpleLockLock(lock);
            if self.status() & transport::EMPTY != 0 {
                c.registers().write_shared_device32(CONFIG, IRQ_DATA);
                if self.status() & transport::EMPTY == 0 {
                    c.registers().write_shared_device32(CONFIG, 0);
                } else {
                    result = kpi_assert_wait_deadline(c.event.get().cast(), 0, absolute);
                }
            }
            kpi_IOSimpleLockUnlock(lock);
            kpi_ml_set_interrupts_enabled(previous);
            if result == -1 {
                kpi_thread_block(None);
            }
        }
    }

    fn barrier(&self) {
        barrier()
    }

    fn owed(&self) -> u32 {
        // SAFETY: All transfers share the same boot lock and counter.
        unsafe { *self.channel.owed.get() }
    }

    fn set_owed(&self, count: u32) {
        // SAFETY: The IOLock also covers late-reply accounting.
        unsafe { *self.channel.owed.get() = count }
    }

    fn publish(&mut self) -> u32 {
        self.channel.publish(self.words)
    }

    fn collect(&mut self) -> &[u32] {
        let source = self.channel.frame();
        for (index, slot) in self.words.iter_mut().enumerate() {
            // SAFETY: Match the published length, bounded by the mapped
            // arena. The completion barrier precedes the first volatile read.
            *slot = unsafe { source.add(index).read_volatile() };
        }
        self.words
    }

    fn failure(&self, reason: &CStr, tag: u32, status: u32) {
        let format =
            c"[pectin:mailbox] property call tag=0x%08x failed: %s (status=0x%08x owed=%u)\n";
        // SAFETY: The mailbox lock covers both counters. The logger borrows
        // the terminated reason only for this synchronous call.
        unsafe {
            let count = self.channel.failures.get();
            if *count >= 16 {
                return;
            }
            *count += 1;
            #[cfg(target_os = "none")]
            pectin_kernel_iokit::log_words(
                format,
                &[
                    u64::from(tag),
                    reason.as_ptr() as u64,
                    u64::from(status),
                    u64::from(self.owed()),
                ],
            );
            #[cfg(not(target_os = "none"))]
            kpi_IOLog(format.as_ptr(), tag, reason.as_ptr(), status, self.owed());
        }
    }
}
