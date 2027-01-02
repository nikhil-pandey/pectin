//! PCIe2 ownership and interrupt routing from platform/bcm2712/rp1.cpp at 33de758c.
#![allow(
    unsafe_code,
    reason = "XNU configuration lock, MMIO banks and the EL2 relay"
)]

use core::arch::asm;
use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};
use pectin_kernel_io_pages::IoPages;
use pectin_kernel_iokit::{LockGuard, Mapping};

use crate::endpoint::{self, Endpoint, PCIE2_BASE};
use crate::msi::{self, Banks, Setup};
use crate::pcie::{self, Registers};

// SAFETY: kernel/runtime/darwin_abi.hpp declares the 26B131 XNU lock
// and mapping interfaces. The release linker checks the full import set.
unsafe extern "C" {
    fn kpi_IOLockAlloc() -> *mut c_void;
    fn kpi_IOLockFree(lock: *mut c_void);
    fn kpi_IOLockLock(lock: *mut c_void);
    fn kpi_IOLockUnlock(lock: *mut c_void);
    fn kpi_ml_io_map(address: u64, size: u64) -> usize;
}

static LOCK: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static mut ENDPOINT: Option<Endpoint> = None;
static mut ROUTING: msi::State = msi::State::EMPTY;
static mut BANKS: Banks<Bank> = Banks {
    table: Bank::empty(),
    bridge: Bank::empty(),
    mip: Bank::empty(),
};

// Unlike the display lock, allocation failure returns immediately even
// if another caller has published a lock since the initial load.
fn configuration_lock() -> *mut c_void {
    let current = LOCK.load(Ordering::Acquire);
    if !current.is_null() {
        return current;
    }
    // SAFETY: XNU returns a fresh lock or null. Only the losing caller
    // releases its private candidate. The installed lock lives for boot.
    unsafe {
        let candidate = kpi_IOLockAlloc();
        if candidate.is_null() {
            return ptr::null_mut();
        }
        match LOCK.compare_exchange(
            ptr::null_mut(),
            candidate,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => candidate,
            Err(winner) => {
                kpi_IOLockFree(candidate);
                winner
            }
        }
    }
}

fn enter(lock: *mut c_void) -> Option<impl Drop> {
    // SAFETY: Only configuration_lock supplies this handle. LockGuard
    // skips null and releases a live lock on this thread exactly once.
    unsafe { LockGuard::enter(lock, |p| kpi_IOLockLock(p), |p| kpi_IOLockUnlock(p)) }
}

// Setup installs one window at a time. After the first successful prepare
// none of the mappings change, including on a request for a different BAR.
struct Bank(UnsafeCell<Mapping>);

impl Bank {
    const fn empty() -> Self {
        Self(UnsafeCell::new(Mapping::EMPTY))
    }

    fn install(&self, pages: &IoPages, bytes: usize) -> bool {
        if pages.length == 0 {
            return false;
        }
        // SAFETY: Setup holds the configuration lock. The page plan covers
        // this RP1 bank. No interrupt can use the bridge before setup succeeds.
        unsafe {
            let mapped = kpi_ml_io_map(pages.start, pages.length);
            (*self.0.get()).install(mapped, pages.displacement, bytes)
        }
    }
}

impl Registers for Bank {
    fn read(&self, offset: u32) -> u32 {
        // SAFETY: Discovery and routing select aligned words within mapped
        // PCIe2, MSI-X, bridge or MIP banks under the configuration lock.
        unsafe { (*self.0.get()).read32(offset as usize) }
    }

    fn write(&self, offset: u32, value: u32) {
        // SAFETY: The same banks cover the selected aligned device word.
        // The IRQ shares the bridge SET register with routing. Both stores
        // use dmb st before and dsb sy after the volatile 32-bit access.
        unsafe { (*self.0.get()).write_shared_device32(offset as usize, value) };
    }
}

/// Either USB or BSD root discovery can arrive first. Configure the shared
/// DMA windows exactly once before returning the first usable endpoint.
pub(super) fn acquire() -> Option<Endpoint> {
    let _guard = enter(configuration_lock())?;
    // SAFETY: Only callers holding this lock inspect or change the cache.
    if let Some(endpoint) = unsafe { ENDPOINT } {
        return Some(endpoint);
    }
    let host = Bank::empty();
    if !host.install(&IoPages::covering(PCIE2_BASE, 0x10000, 16383), 0x10000) {
        return None;
    }
    let endpoint = endpoint::discover(&host)?;
    if endpoint.base == 0 {
        return None;
    }
    // SAFETY: Readers take this same lock, including while inbound DMA
    // setup runs. Keep the final barrier from configure_bcm2712_inbound_dma.
    unsafe { ENDPOINT = Some(endpoint) };
    pcie::inbound(&host);
    // SAFETY: Complete the window writes before unlocking.
    unsafe { asm!("dsb sy", options(nostack, preserves_flags)) };
    Some(endpoint)
}

// SAFETY: Apple USB needs only the translated BAR1 or zero on failure.
#[unsafe(no_mangle)]
extern "C" fn pectin_rp1_acquire_base() -> u64 {
    acquire().map_or(0, |endpoint| endpoint.base)
}

/// # Safety
/// Pass the firmware-enumerated RP1 BAR1 or zero during driver setup.
// SAFETY: All native consumers pass the value returned by discovery.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_rp1_prepare(base: u64) -> bool {
    // SAFETY: Native drivers supply their enumerated RP1 window.
    unsafe { prepare(base) }
}

/// # Safety
/// Pass the firmware-enumerated RP1 BAR1 or zero during driver setup.
pub unsafe fn prepare(base: u64) -> bool {
    let lock = configuration_lock();
    if base == 0 {
        return false;
    }
    let Some(_guard) = enter(lock) else {
        return false;
    };
    let setup = Setup {
        host_base: PCIE2_BASE,
        base,
        last_source: 45, // source(5), checked in driver-gpio/src/interrupts.rs
        page_mask: 16383,
    };
    let routing = &raw mut ROUTING;
    let banks = &raw const BANKS;
    // SAFETY: Only prepare and route borrow the state, under this lock.
    // Only initial setup may alter the banks, before enabling any source.
    unsafe { (*routing).prepare(&Bank::empty(), &*banks, setup, Bank::install) }
}

fn relay(vector: u32, enabled: bool) -> bool {
    let mut result = 0x7777_0008u64;
    // SAFETY: Routing checked vector < 64. EL2 takes SPI relay, INTID and
    // enable in x0, x1 and x2 and returns status in x0, preserving x1/x2.
    unsafe {
        asm!("hvc #0", inout("x0") result, in("x1") 160 + u64::from(vector), in("x2") u64::from(enabled), options(nostack));
    }
    result == 0
}

// SAFETY: The four native arguments are scalars. Routing checks each line,
// vector and count against the successfully prepared banks.
#[unsafe(no_mangle)]
extern "C" fn pectin_rp1_route(line: u32, vector: u32, level: bool, lines: u32) -> bool {
    route(line, vector, level, lines)
}

/// Program one validated RP1 interrupt route under the configuration lock.
pub fn route(line: u32, vector: u32, level: bool, lines: u32) -> bool {
    let Some(_guard) = enter(configuration_lock()) else {
        return false;
    };
    let routing = &raw mut ROUTING;
    let banks = &raw const BANKS;
    // SAFETY: The guard serializes all routing updates. A route before
    // setup fails the entry-count check without touching an empty bank.
    unsafe { (*routing).route(&*banks, line, vector, level, lines, relay) }
}

/// # Safety
/// Acknowledge only a routed RP1 line after successful bridge setup.
// SAFETY: The USB, Ethernet, camera and header handlers supply their own
// enabled sources. The bridge remains mapped even during other routes.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_rp1_acknowledge(line: u32) {
    // SAFETY: Native handlers supply the routed source of their own IRQ.
    unsafe { acknowledge(line) }
}

/// # Safety
/// Acknowledge only a routed RP1 line after successful bridge setup.
pub unsafe fn acknowledge(line: u32) {
    let banks = &raw const BANKS;
    // SAFETY: The successful prepare permanently fixed this mapping.
    // Interrupt acknowledgments never enter the configuration lock.
    unsafe { msi::acknowledge(&(*banks).bridge, line) };
}
