//! BCM2712 SDIO2 DAT1 interrupt from drivers/wifi/sdio_bcm2712_dat1.cpp at db5d1616.
//! Only the worker uses the SDIO command state. The filter and wake path
//! share a stable event address and an interrupt-safe lock until teardown.
#![allow(
    unsafe_code,
    reason = "26B131 interrupt registration, wait channel, MMIO and EL2 relay"
)]

use crate::boot_ffi::{
    kpi_IOBSDRegistryEntryForDeviceTree, kpi_OSMetaClassBase_metaCast, kpi_OSObject_release,
};
use crate::sdio_ffi::{Radio, kpi_IOSleep};
use core::ffi::c_void;
use core::mem::offset_of;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use pectin_kernel_iokit::{Mapping, log_word};

const INTID: u64 = 306; // BCM2712 SDIO2 GIC SPI 274.
const CARD_INTERRUPT: u32 = 1 << 8;
const IEN: u32 = 4;
const INT_PENDING: u32 = 5;
const FUNCTION_INTERRUPTS: u8 = 6;
const MASTER_AND_FUNCTIONS: u8 = 7;
const WAITING: i32 = -1;
type Object = *mut c_void;
type Handler = unsafe extern "C" fn(Object, Object, Object, i32);

// SAFETY: These calls match kernel/runtime/darwin_abi.hpp on 26B131.
unsafe extern "C" {
    pub(super) fn kpi_IOSimpleLockAlloc() -> Object;
    pub(super) fn kpi_IOSimpleLockFree(lock: Object);
    pub(super) fn kpi_IOSimpleLockLock(lock: Object);
    pub(super) fn kpi_IOSimpleLockUnlock(lock: Object);
    pub(super) fn kpi_ml_set_interrupts_enabled(enable: bool) -> bool;
    fn kpi_IOService_registerInterrupt(
        service: Object,
        source: i32,
        target: Object,
        handler: Handler,
        context: Object,
    ) -> i32;
    fn kpi_IOService_enableInterrupt(service: Object, source: i32) -> i32;
    fn kpi_IOService_disableInterrupt(service: Object, source: i32) -> i32;
    fn kpi_IOService_unregisterInterrupt(service: Object, source: i32) -> i32;
    fn kpi_thread_wakeup_prim(event: Object, one: bool, result: i32) -> i32;
    fn kpi_assert_wait_deadline(event: Object, kind: u32, deadline: u64) -> i32;
    fn kpi_thread_block(continuation: Option<unsafe extern "C" fn(Object, i32)>) -> i32;
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Filter {
    lock: Object,
    controller: *const Mapping,
    count: AtomicU32,
    pending: AtomicBool,
    armed: AtomicBool,
}

// The callback never accesses this worker-owned portion of Dat1Interrupt.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Registration {
    nub: Object,
    original: u8,
    busy: u8,
    registered: bool,
    relay_armed: bool,
    changed: bool,
}

const _: () = {
    assert!(size_of::<Filter>() == 24 && align_of::<Filter>() == 8);
    assert!(offset_of!(Filter, lock) == 0 && offset_of!(Filter, controller) == 8);
    assert!(
        offset_of!(Filter, count) == 16
            && offset_of!(Filter, pending) == 20
            && offset_of!(Filter, armed) == 21
    );
    assert!(size_of::<Registration>() == 16 && align_of::<Registration>() == 8);
    assert!(offset_of!(Registration, nub) == 0 && offset_of!(Registration, original) == 8);
    assert!(offset_of!(Registration, busy) == 9 && offset_of!(Registration, registered) == 10);
    assert!(offset_of!(Registration, relay_armed) == 11 && offset_of!(Registration, changed) == 12);
};

fn relay(enabled: bool) -> bool {
    let mut result = 0x7777_0008u64;
    // SAFETY: The existing EL2 SPI relay takes the INTID and enable
    // flag in x1/x2 and returns status in x0. No other registers change.
    unsafe {
        core::arch::asm!("hvc #0",inout("x0")result,in("x1")INTID,in("x2")u64::from(enabled),options(nostack));
    }
    result == 0
}

impl Filter {
    fn mapping(&self) -> &Mapping {
        // SAFETY: The initialized host lends its immutable controller map
        // until after interrupt disable has drained the last handler.
        unsafe { &*self.controller }
    }

    fn signal(&self, enabled: bool) {
        let mapping = self.mapping();
        // SAFETY: DAT1 owns the card bit of the aligned interrupt registers.
        // Drop the GIC signal before disabling detection. Preserve command
        // and error enables even while the single worker is transferring.
        unsafe {
            if !enabled {
                mapping.write_shared_device32(0x38, 0);
            }
            let mask = mapping.read32(0x34) & !CARD_INTERRUPT;
            mapping.write_shared_device32(0x34, if enabled { mask | CARD_INTERRUPT } else { mask });
            if enabled {
                mapping.write_shared_device32(0x38, CARD_INTERRUPT);
            }
        }
    }

    fn locked<T>(&self, action: impl FnOnce() -> T) -> T {
        // SAFETY: Thread callers hold a live lock allocation. Exclude
        // local interrupts while holding the lock, restoring prior state.
        unsafe {
            let previous = kpi_ml_set_interrupts_enabled(false);
            kpi_IOSimpleLockLock(self.lock);
            let result = action();
            kpi_IOSimpleLockUnlock(self.lock);
            kpi_ml_set_interrupts_enabled(previous);
            result
        }
    }

    fn event(&self) -> Object {
        self.pending.as_ptr().cast()
    }

    fn notify(&self) {
        // SAFETY: The worker waits on this stationary field. The kernel
        // compares the event address without dereferencing the flag.
        unsafe {
            kpi_thread_wakeup_prim(self.event(), true, 0);
        }
    }

    fn take(&self) -> bool {
        let pending = self.pending.load(Relaxed);
        self.pending.store(false, Relaxed);
        pending
    }

    pub(super) fn rearm(&self, registration: &mut Registration, host: &mut Radio) -> bool {
        let Some(bits) = host.read(0, INT_PENDING) else {
            return false;
        };
        let busy = bits & FUNCTION_INTERRUPTS != 0;
        // Mailbox ACK can trail the last F2 read. Sleep only after
        // consecutive busy rearms with no intervening progress.
        if busy {
            registration.busy = registration.busy.saturating_add(1);
            if registration.busy >= 2 {
                // SAFETY: The radio worker can sleep before taking the lock.
                unsafe {
                    kpi_IOSleep(1);
                }
            }
        } else {
            registration.busy = 0;
        }
        self.locked(|| {
            if busy {
                if self.armed.load(Relaxed) {
                    self.signal(false);
                }
                self.armed.store(false, Relaxed);
                self.pending.store(true, Relaxed);
            } else if !self.armed.load(Relaxed) {
                self.armed.store(true, Relaxed);
                self.signal(true);
            }
        });
        true
    }
}

unsafe extern "C" fn interrupt(_: Object, context: Object, _: Object, _: i32) {
    // SAFETY: Registration publishes the lock and mapping before enabling
    // interrupts. The stationary filter outlives disable and unregister.
    unsafe {
        let filter = &*context.cast::<Filter>();
        kpi_IOSimpleLockLock(filter.lock);
        if filter.armed.load(Relaxed) && filter.mapping().read32(0x30) & CARD_INTERRUPT != 0 {
            filter.signal(false);
            filter.armed.store(false, Relaxed);
            filter.pending.store(true, Relaxed);
            filter.count.fetch_add(1, Relaxed);
            filter.notify();
        }
        kpi_IOSimpleLockUnlock(filter.lock);
    }
}

// SAFETY: Called once on the worker with a zeroed registration and filter.
// The host and controller mapping are stationary until after unregister.
// The raw filter pointer allows the registered handler to share it as soon
// as registration succeeds, including during the rest of this function.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_dat1_start(
    filter: *mut Filter,
    registration: &mut Registration,
    host: &mut Radio,
    controller: *const Mapping,
) -> bool {
    // SAFETY: The native station owns these records through unregister.
    unsafe { start(filter, registration, host, controller) }
}

/// # Safety
/// Start once with a zeroed filter and registration. Keep both and the
/// controller mapping stationary until release drains the handler.
pub(super) unsafe fn start(
    filter: *mut Filter,
    registration: &mut Registration,
    host: &mut Radio,
    controller: *const Mapping,
) -> bool {
    // SAFETY: The worker is the sole writer until registration. The
    // retained nub and lock are released even after partial setup.
    let filter = unsafe {
        let lock = kpi_IOSimpleLockAlloc();
        if lock.is_null() {
            return false;
        }
        (*filter).lock = lock;
        (*filter).controller = controller;
        let entry = kpi_IOBSDRegistryEntryForDeviceTree(c"/arm-io/sdio2".as_ptr());
        if entry.is_null() {
            return false;
        }
        let nub = kpi_OSMetaClassBase_metaCast(entry, c"IOService".as_ptr());
        if nub.is_null() {
            kpi_OSObject_release(entry);
            return false;
        }
        registration.nub = nub;
        if kpi_IOService_registerInterrupt(nub, 0, nub, interrupt, filter.cast()) != 0 {
            return false;
        }
        registration.registered = true;
        if kpi_IOService_enableInterrupt(nub, 0) != 0 || !relay(true) {
            return false;
        }
        registration.relay_armed = true;
        &*filter
    };
    let Some(original) = host.read(0, IEN) else {
        return false;
    };
    registration.original = original;
    if host
        .write(0, IEN, original | MASTER_AND_FUNCTIONS)
        .is_none()
    {
        return false;
    }
    registration.changed = true;
    if !filter.rearm(registration, host) {
        return false;
    }
    // SAFETY: INTID occupies a single Darwin variadic word.
    unsafe {
        log_word(c"[pectin:wifi] SDIO2 DAT1 enabled (GIC INTID=%u)\n", INTID);
    }
    true
}

// SAFETY: Destruction runs once in thread context, after the station stops
// issuing wakes. The filter may still be active until disable returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_dat1_release(
    filter: &Filter,
    registration: &Registration,
    host: &mut Radio,
) {
    // SAFETY: The native station owns these records through unregister.
    unsafe { release(filter, registration, host) }
}

/// # Safety
/// Call once after the last wake and worker operation. The filter,
/// registration, mapping and host must remain live until this returns.
pub(super) unsafe fn release(filter: &Filter, registration: &Registration, host: &mut Radio) {
    // SAFETY: Registration flags track each completed setup step. A final
    // active handler can only mask the signal. Disable drains it before
    // unregister, card restoration and freeing either retained resource.
    unsafe {
        let nub = registration.nub;
        if registration.registered {
            filter.signal(false);
            kpi_IOService_disableInterrupt(nub, 0);
            if registration.relay_armed {
                relay(false);
            }
            kpi_IOService_unregisterInterrupt(nub, 0);
            if registration.changed {
                let _ = host.write(0, IEN, registration.original);
            }
            log_word(
                c"[pectin:wifi] SDIO2 DAT1 disabled (interrupts=%u)\n",
                u64::from(filter.count.load(Relaxed)),
            );
        }
        if !nub.is_null() {
            kpi_OSObject_release(nub);
        }
        if !filter.lock.is_null() {
            kpi_IOSimpleLockFree(filter.lock);
        }
    }
}

// SAFETY: The worker owns the host and may pause during partial startup.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_dat1_pause(filter: &Filter) {
    if !filter.lock.is_null() {
        filter.locked(|| {
            filter.signal(false);
            filter.armed.store(false, Relaxed);
        });
    }
}

// SAFETY: The worker lends the active registration and host after a drain
// or a successful restart. Only the latter resets the card interrupt bits.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_dat1_rearm(
    filter: &Filter,
    registration: &mut Registration,
    host: &mut Radio,
    restarted: bool,
) -> bool {
    if restarted
        && host
            .write(0, IEN, registration.original | MASTER_AND_FUNCTIONS)
            .is_none()
    {
        return false;
    }
    filter.rearm(registration, host)
}

// SAFETY: One registered worker waits on the filter until its absolute deadline.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_dat1_wait(filter: &Filter, deadline: u64) -> bool {
    filter.wait(deadline)
}

impl Filter {
    pub(super) fn count(&self) -> u32 {
        self.count.load(Relaxed)
    }

    pub(super) fn wait(&self, deadline: u64) -> bool {
        let state = self.locked(|| {
            if self.take() {
                return None;
            }
            // SAFETY: Register the uninterruptible wait under the latch lock.
            // The same event address remains valid until the worker resumes.
            Some(unsafe { kpi_assert_wait_deadline(self.event(), 0, deadline) })
        });
        match state {
            None => true,
            Some(WAITING) => {
                // SAFETY: The wait is armed, the lock is released and interrupts
                // are restored. A null continuation resumes this stack frame.
                unsafe {
                    kpi_thread_block(None);
                }
                self.locked(|| self.take())
            }
            _ => false,
        }
    }
}

// SAFETY: The endpoint publishes this filter only after successful setup
// and holds its owner alive until the synchronous wake request returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_dat1_wake(filter: &Filter) {
    if !filter.lock.is_null() {
        filter.locked(|| {
            filter.pending.store(true, Relaxed);
            filter.notify();
        });
    }
}
