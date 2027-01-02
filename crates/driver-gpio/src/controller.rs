//! Shared RP1 header ABI and interrupt synchronization from drivers/gpio/header.cpp at a31741f9.
#![allow(
    unsafe_code,
    reason = "Darwin wait channels and IOSimpleLock ownership"
)]

use crate::bus::Bus;
use crate::edges::Edges;
use crate::pins::Claims;
use crate::requests::RequestHeader;
use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::sync::atomic::{AtomicPtr, Ordering};
use pectin_kernel_iokit::Mapping;
use pectin_kernel_iokit::class::MetaClass;
use pectin_platform_rp1::Header;

pub(super) type Object = *mut c_void;
pub(super) const BAD_ARGUMENT: i32 = 0xe000_02c2u32 as i32;
pub(super) const IO_ERROR: i32 = 0xe000_02cau32 as i32;
pub(super) const NO_DEVICE: i32 = 0xe000_02c0u32 as i32;
pub(super) const NOT_OPEN: i32 = 0xe000_02cdu32 as i32;
pub(super) const UNSUPPORTED: i32 = 0xe000_02c7u32 as i32;

#[repr(C)]
pub(super) struct Request {
    pub header: RequestHeader,
    pub bytes: [u8; 256],
}

#[repr(C)]
pub(super) struct Reply {
    pub version: u32,
    pub reserved: u32,
    pub claimed: u32,
    pub i2c_hz: u32,
    pub spi_mask: u32,
    pub level: u32,
    pub edges: u32,
    pub hz: u32,
    pub count: u32,
    pub interrupts: u32,
    pub rising: u32,
    pub falling: u32,
    pub bytes: [MaybeUninit<u8>; 256],
}

const _: () = {
    assert!(size_of::<Request>() == 296 && align_of::<Request>() == 4);
    assert!(offset_of!(Request, header) == 0 && offset_of!(Request, bytes) == 40);
    assert!(size_of::<Reply>() == 304 && align_of::<Reply>() == 4);
    assert!(offset_of!(Reply, version) == 0 && offset_of!(Reply, reserved) == 4);
    assert!(offset_of!(Reply, claimed) == 8 && offset_of!(Reply, i2c_hz) == 12);
    assert!(offset_of!(Reply, spi_mask) == 16 && offset_of!(Reply, level) == 20);
    assert!(offset_of!(Reply, edges) == 24 && offset_of!(Reply, hz) == 28);
    assert!(offset_of!(Reply, count) == 32 && offset_of!(Reply, interrupts) == 36);
    assert!(offset_of!(Reply, rising) == 40 && offset_of!(Reply, falling) == 44);
    assert!(offset_of!(Reply, bytes) == 48);
};

// SAFETY: The prototypes match kernel/runtime/darwin_abi.hpp. All event
// addresses are stable fields of the controller, allocated for the boot.
unsafe extern "C" {
    fn kpi_IOSimpleLockLock(lock: Object);
    fn kpi_IOSimpleLockUnlock(lock: Object);
    fn kpi_ml_set_interrupts_enabled(enable: bool) -> bool;
    fn kpi_clock_get_uptime(result: *mut u64);
    fn kpi_absolutetime_to_nanoseconds(absolute: u64, result: *mut u64);
    fn kpi_nanoseconds_to_absolutetime(ns: u64, result: *mut u64);
    fn kpi_assert_wait_deadline(event: Object, interruptible: u32, deadline: u64) -> i32;
    fn kpi_thread_block(continuation: Option<unsafe extern "C" fn(Object, i32)>) -> i32;
    fn kpi_thread_wakeup_prim(event: Object, one_thread: bool, result: i32) -> i32;
}

pub(super) fn time_us(delta: u64) -> u64 {
    let (mut absolute, mut ns) = (0, 0);
    // SAFETY: XNU fills the two local output words synchronously.
    unsafe {
        kpi_clock_get_uptime(&mut absolute);
        kpi_absolutetime_to_nanoseconds(absolute, &mut ns);
    }
    (ns / 1000).wrapping_add(delta)
}

pub(super) fn deadline(ns: u64) -> u64 {
    let (mut now, mut delta) = (0, 0);
    // SAFETY: XNU fills the two local output words synchronously.
    unsafe {
        kpi_clock_get_uptime(&mut now);
        kpi_nanoseconds_to_absolutetime(ns, &mut delta);
    }
    now.wrapping_add(delta)
}

pub(super) fn block(result: i32) -> i32 {
    if result == -1 {
        // SAFETY: The caller enrolled this thread and released the simple
        // lock before blocking. A null continuation resumes on this stack.
        unsafe { kpi_thread_block(None) }
    } else {
        result
    }
}

pub(super) struct EdgeGuard {
    lock: Object,
    previous: Option<bool>,
}

impl EdgeGuard {
    /// # Safety
    /// Supply the permanent controller lock on a client thread.
    pub unsafe fn client(lock: Object) -> Self {
        // SAFETY: Mask local interrupts before taking the same lock as the ISR.
        unsafe {
            let previous = kpi_ml_set_interrupts_enabled(false);
            kpi_IOSimpleLockLock(lock);
            Self {
                lock,
                previous: Some(previous),
            }
        }
    }

    /// # Safety
    /// Supply the permanent controller lock from an interrupt handler.
    pub unsafe fn interrupt(lock: Object) -> Self {
        // SAFETY: IRQ context already has the required interrupt state.
        unsafe { kpi_IOSimpleLockLock(lock) };
        Self {
            lock,
            previous: None,
        }
    }

    pub fn enroll(&self, event: Object, mode: u32, deadline: u64) -> i32 {
        // SAFETY: The guard excludes the IRQ until XNU has enrolled the
        // waiter. The stable address identifies the event and is never read.
        unsafe { kpi_assert_wait_deadline(event, mode, deadline) }
    }

    pub fn wake(&self, event: Object) {
        // SAFETY: The event is an opaque, boot-lifetime address. The same
        // simple lock protects the enrollment and wake-all operations.
        unsafe { kpi_thread_wakeup_prim(event, false, 0) };
    }
}

impl Drop for EdgeGuard {
    fn drop(&mut self) {
        // SAFETY: Unlock first. Only a client saved an interrupt state.
        unsafe {
            kpi_IOSimpleLockUnlock(self.lock);
            if let Some(previous) = self.previous {
                kpi_ml_set_interrupts_enabled(previous);
            }
        }
    }
}

#[repr(C)]
pub(super) struct Service {
    // A client can already compare its provider while another service is
    // being constructed. Each node has just one writer, the startup thread.
    pub node: AtomicPtr<c_void>,
    pub class: UnsafeCell<MetaClass>,
}

impl Service {
    pub fn node(&self) -> Object {
        self.node.load(Ordering::Acquire)
    }
}

#[repr(C)]
pub(super) struct Controller {
    pub nub: Object,
    pub enabled: u32,
    pub edges: Edges,
    pub plan: Header,
    pub lock: Object,
    pub claims: UnsafeCell<Claims>,
    pub wire: Bus,
    pub ssi: Bus,
    pub clocks: Mapping,
    pub gpio: Service,
    pub i2c: Service,
    pub spi: Service,
    pub client_class: UnsafeCell<MetaClass>,
    pub peripheral_class: UnsafeCell<MetaClass>,
    pub client_methods: *mut u64,
    pub client_bytes: u32,
    pub destructor: u32,
}

// The final four bytes were padding in controller.hpp at 7c25e93f.
const _: () = {
    assert!(size_of::<Controller>() == 1408 && align_of::<Controller>() == 8);
    assert!(offset_of!(Controller, edges) == 16 && offset_of!(Controller, plan) == 304);
    assert!(offset_of!(Controller, lock) == 344 && offset_of!(Controller, claims) == 352);
    assert!(offset_of!(Controller, wire) == 928 && offset_of!(Controller, ssi) == 960);
    assert!(offset_of!(Controller, clocks) == 992 && offset_of!(Controller, gpio) == 1008);
    assert!(offset_of!(Controller, i2c) == 1088 && offset_of!(Controller, spi) == 1168);
    assert!(
        offset_of!(Controller, client_class) == 1248
            && offset_of!(Controller, peripheral_class) == 1320
    );
    assert!(
        offset_of!(Controller, client_methods) == 1392
            && offset_of!(Controller, client_bytes) == 1400
    );
};

pub(super) static BOARD: AtomicPtr<Controller> = AtomicPtr::new(core::ptr::null_mut());

/// # Safety
/// Only a published class callback may obtain the retained singleton.
pub(super) unsafe fn board() -> &'static Controller {
    // SAFETY: No service or client is available until startup has installed
    // all immutable fields. IRQs use their own stable subobject pointers.
    unsafe { &*BOARD.load(Ordering::Acquire) }
}

// SAFETY: The successfully mapped controller retains one permanent IOLock.
unsafe extern "C" {
    fn kpi_IOLockLock(lock: Object);
    fn kpi_IOLockUnlock(lock: Object);
}

pub(super) struct ServiceGuard<'a>(&'a Controller);

impl Controller {
    pub fn enter(&self) -> ServiceGuard<'_> {
        // SAFETY: The startup path requires this lock before publication.
        unsafe { kpi_IOLockLock(self.lock) };
        ServiceGuard(self)
    }
}

impl ServiceGuard<'_> {
    pub fn claims(&mut self) -> &mut Claims {
        // SAFETY: All ownership changes use the nonrecursive service lock.
        // This borrow cannot survive a wait, another loan or guard release.
        unsafe { &mut *self.0.claims.get() }
    }
}

impl Drop for ServiceGuard<'_> {
    fn drop(&mut self) {
        // SAFETY: The guard holds the lock and is consumed exactly once.
        unsafe { kpi_IOLockUnlock(self.0.lock) };
    }
}

impl Controller {
    pub fn targets(&self) -> impl Iterator<Item = &pectin_platform_rp1::Target> {
        // SAFETY: Boot discovery retains this immutable, null-terminated
        // list and the copied compatible names for the boot.
        let first = unsafe { self.plan.targets.as_ref() };
        core::iter::successors(first, |target| {
            // SAFETY: Each next link satisfies the same list contract.
            unsafe { target.next.as_ref() }
        })
    }
}
