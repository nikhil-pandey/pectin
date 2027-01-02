//! UARTA and XNU lock ownership for the Pi Bluetooth serial service.
//! Matches BtUartService at d98e877e. No Rust borrow spans a kernel wait.
use crate::h4::{ChipReports, H4Commands, H4Receive};
use crate::port::{Channel, Effects, Port, Work};
use crate::ring::{RX, Ring, TX};
use crate::session::Session;
use crate::worker::{self, Device, Locked, Wait};
use core::ffi::{CStr, c_char, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use pectin_kernel_iokit::Mapping;

pub(super) type Object = *mut c_void;
const DATA: usize = 0;
const ENABLE: usize = 4;
const STATUS: usize = 0x14;
const UNINTERRUPTIBLE: u32 = 0;
const ABORT_SAFE: u32 = 2;
const INTERRUPTED: i32 = 1;
const WAITING: i32 = -1;

// SAFETY: Kernel imports are bound against the selected 26B131 interface.
// The driver linker checks this object's exact import set.
unsafe extern "C" {
    fn kpi_IOLockLock(lock: Object);
    fn kpi_IOLockUnlock(lock: Object);
    fn kpi_IOLockSleep(lock: Object, event: Object, kind: u32) -> i32;
    fn kpi_IOLockSleepDeadline(lock: Object, event: Object, deadline: u64, kind: u32) -> i32;
    fn kpi_IOLockWakeup(lock: Object, event: Object, single: bool);
    pub(super) fn kpi_IOSimpleLockLock(lock: Object);
    pub(super) fn kpi_IOSimpleLockUnlock(lock: Object);
    fn kpi_ml_set_interrupts_enabled(enable: bool) -> bool;
    fn kpi_clock_get_uptime(time: *mut u64);
    fn kpi_absolutetime_to_nanoseconds(time: u64, result: *mut u64);
    fn kpi_nanoseconds_to_absolutetime(ns: u64, result: *mut u64);
    fn kpi_assert_wait_deadline(event: Object, kind: u32, when: u64) -> i32;
    fn kpi_thread_block(continuation: Option<unsafe extern "C" fn(Object, i32)>) -> i32;
    fn kpi_proc_selfname(name: *mut c_char, capacity: i32);
    fn kpi_IORegistryEntry_setPropU64(
        service: Object,
        key: *const c_char,
        value: u64,
        width: u32,
    ) -> bool;
    #[cfg(not(target_os = "none"))]
    pub(super) fn kpi_IOLog(format: *const c_char, ...);
}

#[repr(C)]
pub(super) struct Service {
    base: [MaybeUninit<u8>; 256],
    pub(super) lock: Object,
    pub(super) pinctrl: Mapping,
    pub(super) gpio: Mapping,
    pub(super) uart: Mapping,
    pub(super) rx: *mut [MaybeUninit<u8>; RX],
    rx_head: u32,
    rx_tail: u32,
    rx_count: u32,
    pub(super) tx: *mut [MaybeUninit<u8>; TX],
    tx_head: u32,
    tx_tail: u32,
    tx_count: u32,
    pub(super) flags: u32,
    pub(super) session: Session,
    bluetool: AtomicBool,
    pub(super) ready: bool,
    pub(super) irq_enabled: bool,
    pub(super) pending: bool,
    pub(super) irq_lock: Object,
    pub(super) irq_nub: Object,
    packet: [u8; 264],
    used: u32,
    receiver: H4Receive,
    sent: H4Commands,
    last_rx: u64,
    deliver: bool,
    reports: ChipReports,
    acquire_chan: u32,
    state_chan: u32,
    rx_chan: u32,
    tx_chan: u32,
    pub(super) worker_chan: u32,
    total_tx: AtomicU64,
    total_rx: AtomicU64,
}

const _: () = {
    assert!(size_of::<Service>() == 1048 && align_of::<Service>() == 8);
    assert!(offset_of!(Service, lock) == 256 && offset_of!(Service, uart) == 296);
    assert!(offset_of!(Service, rx) == 312 && offset_of!(Service, tx) == 336);
    assert!(offset_of!(Service, flags) == 356 && offset_of!(Service, session) == 360);
    assert!(offset_of!(Service, bluetool) == 388 && offset_of!(Service, irq_enabled) == 390);
    assert!(offset_of!(Service, pending) == 391 && offset_of!(Service, irq_lock) == 392);
    assert!(offset_of!(Service, packet) == 408 && offset_of!(Service, used) == 672);
    assert!(offset_of!(Service, receiver) == 676 && offset_of!(Service, sent) == 944);
    assert!(offset_of!(Service, last_rx) == 960 && offset_of!(Service, deliver) == 968);
    assert!(offset_of!(Service, reports) == 972 && offset_of!(Service, acquire_chan) == 1008);
    assert!(offset_of!(Service, worker_chan) == 1024 && offset_of!(Service, total_tx) == 1032);
    assert!(offset_of!(Service, total_rx) == 1040);
};

pub(super) struct Uart(*mut Service);

impl Uart {
    /// # Safety
    /// The fully initialized service, UARTA mapping and locks live for the
    /// boot. Only the IOLock holder accesses the queues or client state.
    pub(super) unsafe fn new(service: *mut Service) -> Self {
        Self(service)
    }

    fn worker_event(&self) -> Object {
        // SAFETY: The permanent channel's address is the kernel wait token.
        unsafe { ptr::addr_of_mut!((*self.0).worker_chan).cast() }
    }

    pub(super) fn totals(&self) -> (u64, u64) {
        // SAFETY: Only the post-release log reads these outside the lock.
        // No native code accesses either value after publication.
        unsafe {
            (
                (*self.0).total_tx.load(Relaxed),
                (*self.0).total_rx.load(Relaxed),
            )
        }
    }

    fn with_irq_lock<T>(&self, operation: impl FnOnce(&mut bool) -> T) -> T {
        // SAFETY: The caller verified a live IRQ lock. Disable interrupts
        // before taking it, release before restoring the saved CPU state.
        unsafe {
            let irq = kpi_ml_set_interrupts_enabled(false);
            let lock = (*self.0).irq_lock;
            kpi_IOSimpleLockLock(lock);
            let result = operation(&mut (*self.0).pending);
            kpi_IOSimpleLockUnlock(lock);
            kpi_ml_set_interrupts_enabled(irq);
            result
        }
    }
}

pub(super) fn uptime_us() -> u64 {
    let mut now = 0;
    let mut ns = 0;
    // SAFETY: Both synchronous outputs are initialized stack words.
    unsafe {
        kpi_clock_get_uptime(&mut now);
        kpi_absolutetime_to_nanoseconds(now, &mut ns);
    }
    ns / 1000
}

fn deadline(ns: u64) -> u64 {
    let mut now = 0;
    let mut delta = 0;
    // SAFETY: XNU fills two separate stack words synchronously.
    unsafe {
        kpi_clock_get_uptime(&mut now);
        kpi_nanoseconds_to_absolutetime(ns, &mut delta);
    }
    now.wrapping_add(delta)
}

struct Guard<'a> {
    device: &'a Uart,
}

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        // SAFETY: Only lock() creates the guard. Kernel sleeps return with
        // the same lock held even when the wait was interrupted.
        unsafe { kpi_IOLockUnlock((*self.device.0).lock) };
    }
}

impl Locked for Guard<'_> {
    fn with_port<T>(&mut self, work: impl FnOnce(&mut Port<'_>) -> T) -> T {
        let s = self.device.0;
        // SAFETY: The guard exclusively owns all queue and wire fields.
        // The two disjoint permanent allocations start empty. Only Ring
        // updates their cursors. The IRQ handler's fields stay separate.
        unsafe {
            work(&mut Port {
                rx: Ring::locked(
                    &mut *(*s).rx,
                    &mut (*s).rx_head,
                    &mut (*s).rx_tail,
                    &mut (*s).rx_count,
                ),
                tx: Ring::locked(
                    &mut *(*s).tx,
                    &mut (*s).tx_head,
                    &mut (*s).tx_tail,
                    &mut (*s).tx_count,
                ),
                flags: &mut (*s).flags,
                last_rx: &mut (*s).last_rx,
                deliver: &mut (*s).deliver,
                receiver: &mut (*s).receiver,
                sent: &mut (*s).sent,
                reports: &mut (*s).reports,
                packet: &mut (*s).packet,
                used: &mut (*s).used,
                session: &mut (*s).session,
            })
        }
    }

    fn interrupted(&mut self, wait: Wait) -> bool {
        let s = self.device.0;
        // SAFETY: No queue borrow remains. XNU drops and reacquires the
        // guarded lock, sleeping on the selected permanent event address.
        unsafe {
            let event = match wait {
                Wait::Acquire => ptr::addr_of_mut!((*s).acquire_chan),
                Wait::State => ptr::addr_of_mut!((*s).state_chan),
                Wait::Rx => ptr::addr_of_mut!((*s).rx_chan),
                Wait::Tx => ptr::addr_of_mut!((*s).tx_chan),
            };
            kpi_IOLockSleep((*s).lock, event.cast(), ABORT_SAFE) == INTERRUPTED
        }
    }

    fn poll(&mut self, ns: u64) -> bool {
        let when = deadline(ns);
        // SAFETY: Called only for a port without a working UARTA interrupt.
        // The wait owns the lock transition and returns holding it.
        unsafe {
            kpi_IOLockSleepDeadline(
                (*self.device.0).lock,
                self.device.worker_event(),
                when,
                UNINTERRUPTIBLE,
            );
        }
        true
    }
}

impl Effects for Uart {
    fn status(&self) -> u32 {
        // SAFETY: LSR is a readable word in the 64-byte UARTA window.
        unsafe { (*self.0).uart.read32(STATUS) }
    }

    fn receive(&self) -> u8 {
        // SAFETY: The locked worker checked DR before consuming RBR.
        unsafe { (*self.0).uart.read32(DATA) as u8 }
    }

    fn transmit(&self, byte: u8) {
        // SAFETY: The locked worker checked THRE before writing THR.
        unsafe { (*self.0).uart.write32(DATA, byte.into()) }
    }

    fn now(&self) -> u64 {
        uptime_us()
    }

    fn wake(&self, channel: Channel) {
        let s = self.0;
        // SAFETY: Port operations hold the IOLock. Each channel address
        // remains valid for the lifetime of all waiters.
        unsafe {
            let event = match channel {
                Channel::Rx => ptr::addr_of_mut!((*s).rx_chan),
                Channel::Tx => ptr::addr_of_mut!((*s).tx_chan),
                Channel::State => ptr::addr_of_mut!((*s).state_chan),
            };
            kpi_IOLockWakeup((*s).lock, event.cast(), false);
        }
    }

    fn account(&self, tx: bool) {
        // SAFETY: The counters are permanent, aligned and only accessed
        // atomically, including the diagnostic after releasing the lock.
        unsafe {
            let count = if tx {
                &(*self.0).total_tx
            } else {
                &(*self.0).total_rx
            };
            count.fetch_add(1, Relaxed);
        }
    }

    fn probe(&self, opcode: u16) {
        // SAFETY: Both messages are static and take no arguments.
        unsafe {
            match opcode {
                0xfc79 => log!(c"[pectin:bluetooth] BlueTool probe 0xfc79 -> chip=0x5c (fw already loaded)\n"),
                0x1001 => log!(c"[pectin:bluetooth] BlueTool probe 0x1001 -> LMP_sub=0x0086 (no flash needed)\n"),
                _ => {}
            }
        }
    }

    fn select_client(&self, bluetool: bool) {
        // SAFETY: The boot-lifetime flag is only accessed atomically.
        unsafe { (*self.0).bluetool.store(bluetool, Relaxed) }
    }
}

impl Device for Uart {
    fn lock(&self) -> impl Locked {
        // SAFETY: The caller is a worker or serial method on the live
        // service and may block. The guard pairs this acquisition.
        unsafe { kpi_IOLockLock((*self.0).lock) };
        Guard { device: self }
    }

    fn process(&self, name: &mut [u8; 32]) {
        // SAFETY: proc_selfname writes a terminated string in 32 bytes.
        unsafe { kpi_proc_selfname(name.as_mut_ptr().cast(), 32) };
    }

    fn bluetool(&self) -> bool {
        // SAFETY: The boot-lifetime flag is only accessed atomically.
        unsafe { (*self.0).bluetool.load(Relaxed) }
    }

    fn irq(&self) -> bool {
        // SAFETY: Setup finishes before the worker starts.
        unsafe { (*self.0).irq_enabled && !(*self.0).irq_lock.is_null() }
    }

    fn wake_worker(&self) {
        // SAFETY: The caller holds the port lock. The IRQ lock, when
        // present, also protects pending from asynchronous IRQ delivery.
        unsafe {
            if !(*self.0).irq_lock.is_null() {
                self.with_irq_lock(|pending| *pending = true);
            }
            kpi_IOLockWakeup((*self.0).lock, self.worker_event(), false);
        }
    }

    fn wake_acquire(&self) {
        // SAFETY: Release owns the lock and this permanent event address.
        unsafe {
            kpi_IOLockWakeup(
                (*self.0).lock,
                ptr::addr_of_mut!((*self.0).acquire_chan).cast(),
                false,
            )
        }
    }

    fn interrupt(&self, work: Work) -> bool {
        let when = deadline(work.sleep_ns);
        // SAFETY: Only the interrupt schedule enters with a live IRQ lock.
        // The IRQ handler and worker serialize enable writes under it.
        unsafe {
            let waiting = self.with_irq_lock(|pending| {
                let wait = worker::arm(pending, work, self, |enable| {
                    (*self.0).uart.write32(ENABLE, enable.into());
                });
                wait && kpi_assert_wait_deadline(self.worker_event(), UNINTERRUPTIBLE, when)
                    == WAITING
            });
            if waiting {
                kpi_thread_block(None);
            }
        }
        true
    }

    fn publish(&self, report: &ChipReports, chip: bool) {
        let number = |key: &CStr, value: u32, width| {
            // SAFETY: The worker retains the service, and setters copy
            // these scalar values before returning. No port lock is held.
            unsafe {
                kpi_IORegistryEntry_setPropU64(self.0.cast(), key.as_ptr(), value.into(), width)
            };
        };
        number(c"PectinChipQueries", report.queries, 32);
        number(c"PectinChipReplies", report.replies, 32);
        number(c"PectinChipSubstitutions", report.substituted, 32);
        number(c"PectinCancelCommands", report.cancels, 32);
        number(c"PectinCancelReplies", report.cancel_replies, 32);
        number(c"PectinCancelRepliesWithheld", report.withheld, 32);
        number(
            c"PectinCancelCompletionsWithheld",
            report.completions_withheld,
            32,
        );
        if chip {
            number(c"PectinLastChipStatus", report.status.into(), 8);
            number(c"PectinLastChipID", report.chip.into(), 8);
            number(c"PectinLastChipLength", report.length.into(), 8);
        }
    }
}
