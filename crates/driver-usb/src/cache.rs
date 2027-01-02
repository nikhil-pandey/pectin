//! ARM64 cache maintenance from drivers/usb/apple_usb_dma.cpp at 96b915a6.
//! Adapted from Cam396/ProjectMalum (MIT), copyright (c) 2026 cam396.
//! See docs/apple-usb.md and third_party/licenses/cam396.txt.
#![allow(
    unsafe_code,
    reason = "Kernel USB descriptor callbacks and ARM cache instructions"
)]

use crate::dma;
use core::arch::asm;
use core::ffi::c_void;

const INCOHERENT_IO_FLUSH: u32 = 1;
type Translate = unsafe extern "C" fn(u64) -> usize;
type GetSegment = unsafe extern "C" fn(*mut c_void, u64, *mut u64, u32) -> u64;
type SetCacheMode = unsafe extern "C" fn(usize, u64, u32) -> bool;

/// # Safety
/// The kernel must own a live mapping of every cache line touched. The caller
/// coordinates ownership with RP1 for the entire clean or clean-and-invalidate.
unsafe fn maintain(address: usize, length: u64, invalidate: bool) {
    let ctr: u64;
    // SAFETY: The driver runs at EL1. Sample DminLine before ordering prior accesses.
    unsafe {
        asm!("mrs {}, ctr_el0", out(reg) ctr, options(nostack, preserves_flags));
        asm!("dsb sy", options(nostack, preserves_flags));
    }
    dma::lines(address, length, ctr, |line| {
        // SAFETY: Each aligned line intersects the caller's mapped range.
        unsafe {
            if invalidate {
                asm!("dc civac, {}", in(reg) line, options(nostack, preserves_flags));
            } else {
                asm!("dc cvac, {}", in(reg) line, options(nostack, preserves_flags));
            }
        }
    });
    // SAFETY: Complete the entire range before translation or ownership changes.
    unsafe { asm!("dsb sy", options(nostack, preserves_flags)) };
}

/// # Safety
/// The segment must stay CPU-owned and mapped by ml_static_ptovirt until return.
// SAFETY: apple_usb_dma.cpp supplies the translation function before publishing the segment.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_usb_dma_output(physical: u64, length: u64, translate: Translate) {
    dma::pages(physical, length, |page, bytes| {
        // SAFETY: Each fragment fits the kernel page returned by the translator.
        unsafe { maintain(translate(page), bytes, true) };
    });
}

/// # Safety
/// Keep the descriptor and its GetPhysicalSegment method live. The method
/// writes the available length synchronously. Its CPU-physical segments must
/// remain mapped by ml_static_ptovirt for the caller's I/O operation.
// SAFETY: apple_usb_dma.cpp obtains the total and method from the same live descriptor.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_usb_dma_sync(
    descriptor: *mut c_void,
    operation: u32,
    total: u64,
    offset: u64,
    length: u64,
    next: GetSegment,
    translate: Translate,
) -> bool {
    dma::synchronize(
        total,
        offset,
        length,
        |offset, options| {
            let mut available = 0;
            // SAFETY: The offset lies inside the descriptor. Only this call
            // can write the local segment length and it retains no pointer.
            let physical = unsafe { next(descriptor, offset, &mut available, options) };
            (physical, available)
        },
        |page, bytes| {
            // SAFETY: This fragment of the current segment stays inside one
            // live kernel mapping for the duration of the operation.
            unsafe { maintain(translate(page), bytes, operation == INCOHERENT_IO_FLUSH) };
        },
    )
}

/// # Safety
/// The dedicated ring allocation must cover the whole page-rounded capacity.
/// Keep it private and mapped across the synchronous kernel cache-mode change.
// SAFETY: apple_usb_dma.cpp supplies a newly allocated kernel-task buffer.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_usb_dma_ring(
    address: usize,
    capacity: usize,
    remap: SetCacheMode,
) -> bool {
    dma::ring(
        address,
        capacity,
        |bytes| {
            // SAFETY: The newly allocated pages remain CPU-owned on both passes.
            unsafe { maintain(address, bytes, true) };
        },
        |bytes, mode| {
            // SAFETY: The allocation covers this aligned range and the native
            // callback sets attributes in the same kernel task.
            unsafe { remap(address, bytes, mode) }
        },
    )
}
