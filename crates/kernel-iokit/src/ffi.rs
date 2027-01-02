//! C linkage for native/pages.hpp and platform/bcm2712/hdmi_access.hpp.
#![allow(unsafe_code, reason = "C linkage and the kernel panic trap")]

use crate::{LifetimeMutex, Mapping, mmio};

/// # Safety
/// Supply the immutable HDMI lock operations and shared pointer slot.
// SAFETY: The display guard retains ownership of the native enter and leave.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_iokit_lifetime_handle(mutex: &LifetimeMutex) -> *mut core::ffi::c_void {
    // SAFETY: Both drivers share one boot-lifetime IOLock slot.
    unsafe { mutex.get_or_create() }
}

// SAFETY: Ethernet and PCIe supply their live mapping, aligned status
// offset, and the synchronous now_usec and IODelay functions.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_iokit_wait_clear(
    mapping: &Mapping,
    offset: u32,
    mask: u32,
    budget: u64,
    interval: u32,
    now: extern "C" fn() -> u64,
    delay: extern "C" fn(u32),
) -> bool {
    mmio::wait_until(
        budget,
        interval,
        || now(),
        // SAFETY: The status register stays readable throughout this wait.
        || unsafe { mapping.read32(offset as usize) & mask == 0 },
        |us| {
            if us != 0 {
                delay(us);
            } else {
                #[cfg(target_arch = "aarch64")]
                // SAFETY: YIELD is a register-preserving processor hint.
                unsafe {
                    core::arch::asm!("yield", options(nostack, preserves_flags))
                };
            }
        },
    )
}

/// # Safety
/// Lend a private mapping and the synchronous XNU page mapper. A nonzero
/// return from the mapper must cover the requested pages for the boot.
// SAFETY: The native owner publishes the region after successful mapping.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_iokit_map(
    mapping: &mut Mapping,
    address: u64,
    bytes: usize,
    map_pages: unsafe extern "C" fn(u64, u64) -> usize,
) -> bool {
    // SAFETY: The callback accepts an aligned base and complete 16 KiB pages.
    mapping.map(address, bytes, |start, length| unsafe {
        map_pages(start, length)
    })
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
