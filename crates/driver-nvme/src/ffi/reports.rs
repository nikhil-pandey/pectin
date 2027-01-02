//! Controller discovery and SMART sampling from nvme_bcm2712.cpp and
//! native/nvme.hpp at 594a223f. The native owner keeps the DMA page.

use super::Admin;
use crate::identify::{ControllerInfo, Report, SmartHealth};
use crate::queue::{Command, Outcome};
use crate::smart::{HealthLog, Sample};
use core::mem::offset_of;
use pectin_platform_pcie::dma;

const _: () = {
    assert!(size_of::<ControllerInfo>() == 192 && align_of::<ControllerInfo>() == 8);
    assert!(offset_of!(ControllerInfo, online) == 0 && offset_of!(ControllerInfo, pcie_gen) == 1);
    assert!(
        offset_of!(ControllerInfo, pcie_width) == 2 && offset_of!(ControllerInfo, revision_id) == 3
    );
    assert!(
        offset_of!(ControllerInfo, vendor_id) == 4 && offset_of!(ControllerInfo, device_id) == 6
    );
    assert!(
        offset_of!(ControllerInfo, subsys_vendor_id) == 8
            && offset_of!(ControllerInfo, subsys_id) == 10
    );
    assert!(
        offset_of!(ControllerInfo, link_status) == 12
            && offset_of!(ControllerInfo, nvme_version) == 16
    );
    assert!(
        offset_of!(ControllerInfo, sector_bytes) == 20
            && offset_of!(ControllerInfo, total_blocks) == 24
    );
    assert!(offset_of!(ControllerInfo, max_transfer_bytes) == 32);
    assert!(
        offset_of!(ControllerInfo, hmpre_pages) == 36
            && offset_of!(ControllerInfo, hmmin_pages) == 40
    );
    assert!(
        offset_of!(ControllerInfo, hmminds_pages) == 44 && offset_of!(ControllerInfo, hmmaxd) == 48
    );
    assert!(
        offset_of!(ControllerInfo, hmb_bytes) == 56 && offset_of!(ControllerInfo, rtd3e_us) == 64
    );
    assert!(
        offset_of!(ControllerInfo, supports_trim) == 68
            && offset_of!(ControllerInfo, supports_vwc) == 69
    );
    assert!(offset_of!(ControllerInfo, model) == 70 && offset_of!(ControllerInfo, serial) == 111);
    assert!(
        offset_of!(ControllerInfo, firmware) == 132 && offset_of!(ControllerInfo, smart) == 144
    );
    assert!(size_of::<SmartHealth>() == 48 && align_of::<SmartHealth>() == 8);
    assert!(offset_of!(SmartHealth, valid) == 0 && offset_of!(SmartHealth, critical_warning) == 1);
    assert!(
        offset_of!(SmartHealth, temperature_k) == 2 && offset_of!(SmartHealth, avail_spare) == 4
    );
    assert!(
        offset_of!(SmartHealth, avail_spare_thresh) == 5 && offset_of!(SmartHealth, pct_used) == 6
    );
    assert!(
        offset_of!(SmartHealth, data_units_read) == 8
            && offset_of!(SmartHealth, data_units_written) == 16
    );
    assert!(
        offset_of!(SmartHealth, power_cycles) == 24
            && offset_of!(SmartHealth, power_on_hours) == 32
    );
    assert!(offset_of!(SmartHealth, media_errors) == 40);
    assert!(size_of::<HealthLog>() == 528 && align_of::<HealthLog>() == 8);
    assert!(offset_of!(HealthLog, bytes) == 0 && offset_of!(HealthLog, next_us) == 512);
    assert!(offset_of!(HealthLog, available) == 520);
    assert!(size_of::<Sample>() == 4 && Sample::Unavailable as u32 == 0);
    assert!(Sample::Cached as u32 == 1 && Sample::Refreshed as u32 == 2);
};

/// # Safety
/// Keep N readable bytes in one allocation at address for this access.
unsafe fn byte<const N: usize>(address: *const u8, offset: usize) -> u8 {
    assert!(offset < N);
    // SAFETY: The checked offset fits the live mapping. Preserve byte reads
    // for uncached and unaligned fields, including the text and counters.
    unsafe { address.add(offset).read_volatile() }
}

/// # Safety
/// The pointer must name a completed, mapped report with N readable bytes
/// in one allocation until the last read. Never borrow the DMA page as a slice.
unsafe fn completed<const N: usize>(address: &*const u8) -> Report<impl Fn(usize) -> u8 + '_> {
    Report(move |offset| {
        // SAFETY: The caller keeps the completed page readable for this borrow.
        unsafe { byte::<N>(*address, offset) }
    })
}

// Ordinary driver memory uses the same volatile byte reads as the DMA page.
pub(crate) fn stored<const N: usize>(bytes: &[u8; N]) -> Report<impl Fn(usize) -> u8 + '_> {
    Report(move |offset| {
        // SAFETY: The live immutable array covers all N bytes.
        unsafe { byte::<N>(bytes.as_ptr(), offset) }
    })
}

/// # Safety
/// Lend the live admin queue and synchronous callbacks as for pectin_nvme_admin.
/// Keep the 4096-byte scratch mapping at physical live through both completions.
/// Lend initialized, exclusive, disjoint outputs. The queue callbacks must not
/// access them. Each successful command supplies a complete readable page.
// SAFETY: Discovery runs before publication, with the admin queue serialized.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_nvme_identify(
    admin: &Admin,
    physical: u64,
    scratch: *const u8,
    info: &mut ControllerInfo,
    controller: &mut [u8; 4096],
    namespace: &mut [u8; 4096],
) -> bool {
    let address = dma(physical);
    if admin.execute(&mut Command::identify(false, address), |_| {}) != Outcome::Success {
        return false;
    }
    // SAFETY: The completed controller page is read before the next submission.
    unsafe { completed::<4096>(&scratch) }.controller(info, controller);
    if admin.execute(&mut Command::identify(true, address), |_| {}) != Outcome::Success {
        return false;
    }
    // SAFETY: The namespace completion has replaced the page in the same mapping.
    unsafe { completed::<4096>(&scratch) }.save_namespace(info, namespace)
}

pub(crate) fn sample<R: Fn(usize) -> u8>(
    now: u64,
    log: &mut HealthLog,
    summary: &mut SmartHealth,
    fetch: impl FnOnce() -> Option<Report<R>>,
) -> Sample {
    let result = log.sample(now, fetch);
    if result == Sample::Refreshed {
        stored(&log.bytes).health(summary);
    }
    result
}

/// # Safety
/// Lend the admin port as for Identify and a non-throwing DMA load barrier.
/// The scratch page must match physical and contain 512 readable bytes after
/// success and the barrier. Lend distinct, initialized, exclusive log and
/// summary records untouched by the queue and barrier callbacks.
// SAFETY: The native driver holds the disk lock or is still in discovery.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_nvme_sample(
    admin: &Admin,
    physical: u64,
    scratch: *const u8,
    barrier: unsafe extern "C" fn(),
    now: u64,
    log: &mut HealthLog,
    summary: &mut SmartHealth,
) -> Sample {
    sample(now, log, summary, || {
        if admin.execute(&mut Command::health(dma(physical)), |_| {}) != Outcome::Success {
            return None;
        }
        // SAFETY: The driver's dsb ld orders the completed log before any read.
        unsafe { barrier() };
        if scratch.is_null() {
            return None;
        }
        // SAFETY: The completed page remains mapped until after the snapshot.
        Some(unsafe { completed::<512>(&scratch) })
    })
}
