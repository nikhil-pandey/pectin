//! Early PL011 diagnostics discovery from platform/bcm2712/uart_log.hpp at 29bbbd5f.
#![allow(
    unsafe_code,
    reason = "XNU registry objects, UART publication and volatile access"
)]

mod format;

use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char, c_void};
use core::mem::offset_of;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use pectin_kernel_iokit::Mapping;

type Object = *mut c_void;

const DEBUG: u64 = 0x10_7d00_1000;
pub(super) const HEADER: u64 = 0x1c_0003_0000;

/// The diagnostics writers retain this state, including their private lock.
#[repr(C)]
pub struct Console {
    port: UnsafeCell<Mapping>,
    physical: AtomicU64,
    lock: AtomicU32,
}

const _: () = {
    assert!(size_of::<Console>() == 32 && align_of::<Console>() == 8);
    assert!(offset_of!(Console, port) == 0 && offset_of!(Console, physical) == 16);
    assert!(offset_of!(Console, lock) == 24);
};

// SAFETY: These are the IORegistry, OSData and mapping functions declared
// by kernel/runtime/darwin_abi.hpp for the selected XNU release.
unsafe extern "C" {
    fn kpi_IOBSDRegistryEntryForDeviceTree(path: *const c_char) -> Object;
    fn kpi_IORegistryEntry_copyProperty(entry: Object, key: *const c_char) -> Object;
    fn kpi_OSMetaClassBase_metaCast(object: *const c_void, class: *const c_char) -> Object;
    fn kpi_OSData_getLength(data: *const c_void) -> u32;
    fn kpi_OSData_getBytesNoCopy(data: *const c_void) -> *const c_void;
    fn kpi_OSObject_release(object: *const c_void);
    fn kpi_ml_io_map(address: u64, bytes: u64) -> usize;
}

/// # Safety
/// Run once on the startup thread with the permanent diagnostics state,
/// before service publication. Never replace a published mapping.
pub unsafe fn prepare_console(console: &'static Console) {
    // SAFETY: A successful lookup and property copy each return one
    // retained object. The OSData bytes are live until its release and
    // need not be naturally aligned. The Apple tree stores two u64 words.
    unsafe {
        let node = kpi_IOBSDRegistryEntryForDeviceTree(c"/arm-io/uart0".as_ptr());
        if node.is_null() {
            return;
        }
        let reg = kpi_IORegistryEntry_copyProperty(node, c"reg".as_ptr());
        kpi_OSObject_release(node);
        if reg.is_null() {
            return;
        }
        let mut range = [0u64; 2];
        if !kpi_OSMetaClassBase_metaCast(reg, c"OSData".as_ptr()).is_null()
            && kpi_OSData_getLength(reg) as usize == size_of_val(&range)
        {
            range = kpi_OSData_getBytesNoCopy(reg)
                .cast::<[u64; 2]>()
                .read_unaligned();
        }
        kpi_OSObject_release(reg);
        let physical = range[0].wrapping_add(1 << 36);
        if matches!(physical, DEBUG | HEADER)
            && range[1] == 4096
            && (*console.port.get())
                .map(physical, 0x100, |start, bytes| kpi_ml_io_map(start, bytes))
            && (*console.port.get()).read32(0x30) & 0x101 == 0x101
        {
            console.physical.store(physical, Ordering::Release);
        }
    }
}

// SAFETY: Startup alone writes the mapping, publishing it once with the
// physical address. Writers never touch it before an acquire observes
// that publication. The try-lock serializes all subsequent MMIO traffic.
unsafe impl Sync for Console {}

impl Console {
    pub const fn unmapped() -> Self {
        Self {
            port: UnsafeCell::new(Mapping::EMPTY),
            physical: AtomicU64::new(0),
            lock: AtomicU32::new(0),
        }
    }

    pub(super) fn physical(&self) -> u64 {
        self.physical.load(Ordering::Acquire)
    }

    pub fn ready(&self) -> bool {
        self.physical() != 0
    }

    /// # Safety
    /// Every non-null %s argument must point to a stable, terminated byte
    /// string until formatting finishes. Each argument occupies one word.
    pub unsafe fn log_words(&self, format: &CStr, words: &[u64]) {
        let mut buffer = [0; 256];
        // SAFETY: The caller lends the strings for this synchronous call.
        let bytes = unsafe { format::line(&mut buffer, format, words) };
        if !self.ready() || self.lock.swap(1, Ordering::Acquire) != 0 {
            return;
        }
        // SAFETY: This caller owns the transmitter. The acquired physical
        // address publishes the permanent, initialized PL011 mapping.
        unsafe {
            let port = &*self.port.get();
            for &byte in bytes {
                if byte == b'\n' && !transmit(port, b'\r') {
                    break;
                }
                if !transmit(port, byte) {
                    break;
                }
            }
        }
        self.lock.store(0, Ordering::Release);
    }
}

// Direct timeout diagnostics from platform/bcm2712/uart_log.hpp at 6be6e51c.
// Read the system counter only for a full FIFO. Each byte gets a fresh
// deadline, including the carriage return inserted before a newline.
unsafe fn transmit(port: &Mapping, byte: u8) -> bool {
    use core::arch::asm;
    const FULL: u32 = 1 << 5;
    // SAFETY: The console lock covers the PL011 FR and DR accesses at
    // their 32-bit widths. XNU exposes the architectural timers at EL1.
    unsafe {
        if port.read32(0x18) & FULL != 0 {
            let frequency: u64;
            let start: u64;
            asm!("mrs {}, cntfrq_el0", out(reg) frequency, options(nostack, preserves_flags));
            asm!("isb", "mrs {}, cntvct_el0", out(reg) start, options(nostack, preserves_flags));
            while port.read32(0x18) & FULL != 0 {
                let now: u64;
                asm!("mrs {}, cntvct_el0", out(reg) now, options(nostack, preserves_flags));
                if now.wrapping_sub(start) >= frequency >> 9 {
                    return false;
                }
            }
        }
        port.write32(0, u32::from(byte));
    }
    true
}
