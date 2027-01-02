//! The decoder's single IOMMU mapping from drivers/video/hevc_bus.cpp at 260ac618.
#![allow(
    unsafe_code,
    reason = "Kernel mapping, ordered MMIO and ARM cache maintenance"
)]

use crate::engine;
use core::arch::asm;
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use pectin_kernel_io_pages::IoPages;

const PAGE_SIZE: usize = 16_384;
const PAGE: IoPages = IoPages::covering(0x1000004000, PAGE_SIZE, PAGE_SIZE as u64 - 1);
const BASE: u32 = 0x1100;
const SHARED: u32 = 0xa00;
const _: () = {
    assert!(PAGE.length == PAGE_SIZE as u64 && PAGE.displacement == 0);
    assert!(BASE + SHARED == 0x1b00 && BASE + SHARED + 4 <= PAGE_SIZE as u32);
};

// A competing caller may observe a complete mapping or retry later. Never
// create a second alias for this page, even while the first map is pending.
static MAPPING: AtomicU32 = AtomicU32::new(0);
static ADDRESS: AtomicUsize = AtomicUsize::new(0);

/// # Safety
/// Supply the synchronous, non-throwing kernel I/O mapper. Its nonzero
/// result must be an aligned device page retained for the entire boot.
/// The freestanding BCM2712 driver uses Cortex-A76 with FEAT_LSE.
// SAFETY: The native engine supplies kpi_ml_io_map before any bus access.
#[cfg_attr(target_os = "none", target_feature(enable = "lse"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_hevc_map(map: unsafe extern "C" fn(u64, u64) -> usize) -> bool {
    if let Err(state) = MAPPING.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire) {
        return state == 2;
    }
    // SAFETY: Only the fixed 16 KiB IOMMU page is requested by the winner.
    let address = unsafe { map(PAGE.start, PAGE.length) };
    if address != 0 {
        ADDRESS.store(address, Ordering::Relaxed);
    }
    MAPPING.store(if address != 0 { 2 } else { 0 }, Ordering::Release);
    address != 0
}

fn register(reg: u32) -> *mut u32 {
    let offset = BASE.wrapping_add(reg);
    core::ptr::without_provenance_mut(
        ADDRESS
            .load(Ordering::Relaxed)
            .wrapping_add(offset as usize),
    )
}

/// # Safety
/// The serialized engine must have acquired the page and supplied a readable
/// Reg from native/bus.hpp. At IOMMU4 and IOMMU5 only CTRL may be sampled.
unsafe fn read(reg: u32) -> u32 {
    // SAFETY: The aligned register is in the permanently mapped device page
    // outside Rust allocations. Order later loads after this one.
    unsafe {
        let value = register(reg).read_volatile();
        asm!("dmb ld", options(nostack, preserves_flags));
        value
    }
}

/// # Safety
/// Hold exclusive control of the mapped decoder domain for this write.
unsafe fn write(reg: u32, value: u32) {
    // MMU2 control, root, cap, start, end, misc, illegal page and IOMMUC.
    if matches!(reg, 0 | 4 | 0x14 | 0x1c | 0x20 | 0x24 | 0x30 | SHARED) {
        // SAFETY: Each permitted offset selects one writable aligned device
        // word. Complete the store before returning to the engine.
        unsafe {
            asm!("dmb st", options(nostack, preserves_flags));
            register(reg).write_volatile(value);
            asm!("dsb sy", options(nostack, preserves_flags));
        }
    }
}

/// # Safety
/// Supply the mapped, readable register as required by read.
// SAFETY: The engine owns the bus and uses the fixed Reg definitions.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_hevc_read(reg: u32) -> u32 {
    // SAFETY: The native caller holds the domain throughout the read.
    unsafe { read(reg) }
}

/// # Safety
/// Keep exclusive ownership of the mapped domain as required by write.
// SAFETY: The native engine serializes initialization and cache maintenance.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_hevc_write(reg: u32, value: u32) {
    // SAFETY: The store is further restricted to the original writable set.
    unsafe { write(reg, value) }
}

/// # Safety
/// The engine must own the mapped domain and select CTRL or IOMMUC.
/// Supply a synchronous non-throwing microsecond clock.
// SAFETY: translate issues each request under singleton engine ownership.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_hevc_flush(
    reg: u32,
    value: u32,
    request: u32,
    busy: u32,
    expected: u32,
    usec: unsafe extern "C" fn() -> u64,
) -> bool {
    // SAFETY: The caller holds this writable register through the poll.
    // Preserve the additional completion barrier before the first sample.
    unsafe {
        write(reg, value);
        asm!("dsb sy", options(nostack, preserves_flags));
    }
    engine::flush(
        request,
        busy,
        expected,
        // SAFETY: Poll the same live register that received the request.
        || unsafe { read(reg) },
        // SAFETY: The kernel timer stays available until the poll completes.
        || unsafe { usec() },
    )
}

/// # Safety
/// Supply exclusive, mapped whole host pages cleaned before device use.
/// Device writes must be complete and the CPU must have no dirty aliases.
// SAFETY: The engine lends its fault page or a completed mapped frame.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_hevc_acquire(address: *mut u8, bytes: usize) {
    // SAFETY: Invalidate every 64-byte line in the exclusive range. Cleaning
    // stale lines here could overwrite the decoder's output.
    unsafe {
        asm!("dsb sy", options(nostack, preserves_flags));
        for offset in (0..bytes).step_by(64) {
            asm!("dc ivac, {}", in(reg) address.wrapping_add(offset), options(nostack, preserves_flags));
        }
        asm!("dsb sy", options(nostack, preserves_flags));
    }
}
