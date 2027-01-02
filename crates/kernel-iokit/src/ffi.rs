//! C linkage for native/pages.hpp.
#![allow(unsafe_code, reason = "C linkage and the kernel panic trap")]

use crate::Mapping;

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
