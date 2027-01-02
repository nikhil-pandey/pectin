//! recording.h ABI. The compositor mutex serializes recording changes.
//! The AIR renderer observes a separate release/acquire handoff per receipt.
#![allow(
    unsafe_code,
    reason = "Native recording storage and shared render-pass receipts"
)]

use crate::batch::SyncHistory;
use crate::order_ffi::Native;
use crate::picture::Drawn;
use crate::receipt_ffi::deliver;
use crate::recording;
use crate::runtime::Failure;
use crate::storage::Foreign;
use crate::submission::Recovery;
#[cfg(feature = "comparison")]
use crate::{
    display::Target,
    recording::{Receipt, Recording},
    submission::Slots,
};

#[cfg(feature = "comparison")]
/// # Safety
/// Lend the initialized recording exclusively after the native job opens.
// SAFETY: Unique definition matching recording.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_begin_recording(
    state: &mut Recording,
    target: Target,
    surface: u32,
    generation: u64,
) {
    state.begin(target, surface, generation);
}

#[cfg(feature = "comparison")]
/// # Safety
/// Lend the current recording exclusively under the compositor lock.
// SAFETY: Unique definition matching recording.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_record_write(state: &mut Recording, handle: u32, generation: u64) {
    state.wrote(handle, generation);
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply the initialized open recording under the compositor lock.
// SAFETY: Unique definition matching recording.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_can_share(
    state: &Recording,
    target: Target,
    held: bool,
    adding: bool,
) -> bool {
    state.can_share(&target, held, adding)
}

#[cfg(feature = "comparison")]
/// # Safety
/// Exclusively lend a recording with space for one more successful mf_job_call.
/// Per mfws.h the owner retains the aligned receipt until publication, disjoint
/// from compositor storage and other passes. Access it only atomically until then.
// SAFETY: Unique definition matching recording.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_record_part(state: &mut Recording, receipt: Receipt, draws: u32) {
    state.add(receipt, draws);
}

#[cfg(feature = "comparison")]
/// # Safety
/// Lend the sole owning recording exclusively. Its pending receipts satisfy
/// the mfws_call lifetime and atomic access contract above.
// SAFETY: Unique definition matching recording.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_publish_parts(state: &mut Recording, value: u64) {
    // SAFETY: Each still-owned receipt is delivered once before losing its address.
    state.publish(|receipt| unsafe { deliver(receipt, value) });
}

/// # Safety
/// Supply the order.h controller under g_lock after a successful submit.
/// The closed recording owns valid pending receipts as in mfws.h. The
/// initialized source wrappers and exclusive history are disjoint from
/// controller state and remain untouched during the diagnostic query.
pub(crate) unsafe fn publish_recording(
    order: &Native,
    sources: &Foreign,
    synced: &mut SyncHistory,
    target: u32,
    receipt: u64,
) {
    // SAFETY: The controller is exclusively available between callbacks.
    let mut jobs = unsafe { order.driver() };
    recording::submitted(&mut jobs, sources, synced, target, |address| {
        // SAFETY: Each shared pass keeps its receipt live until this release.
        unsafe { deliver(address, receipt) }
    });
}

#[cfg(feature = "comparison")]
/// # Safety
/// Exclusively lend disjoint recordings, slot indices and picture history
/// under the lock. All pending receipt addresses satisfy mfws_call's contract.
// SAFETY: Unique definition matching recording.h. MF_PART_FAILED is UINT64_MAX.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_lose_recordings(
    open: &mut Recording,
    parked: &mut Recording,
    slots: &mut Slots,
    history: &mut [Drawn; 256],
) {
    recording::lost(open, parked, slots, history, |receipt| {
        // SAFETY: Only the owning copy retains the pending receipt.
        unsafe { deliver(receipt, u64::MAX) }
    });
}

#[cfg(feature = "comparison")]
/// # Safety
/// Hold g_lock, lend the order.h state, recovery and history disjointly,
/// and retain all pending AIR receipts until their final release stores.
// SAFETY: Unique runtime.h definition. MF_PART_FAILED is UINT64_MAX.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ws_failed_job(
    order: &Native,
    history: &mut [Drawn; 256],
    recovery: &mut Recovery,
) -> Failure {
    // SAFETY: The native draw and pool failures release their storage loans.
    unsafe { failed_job(order, history, recovery) }
}

/// # Safety
/// Hold the queue lock with disjoint recovery and history, and keep every
/// pending AIR receipt live until its release store.
pub(crate) unsafe fn failed_job(
    order: &Native,
    history: &mut [Drawn; 256],
    recovery: &mut Recovery,
) -> Failure {
    // SAFETY: The native lock grants exclusive access between callbacks.
    let mut jobs = unsafe { order.driver() };
    recording::failed(&mut jobs, history, recovery, |address| {
        // SAFETY: Only the owning recording retains a pending receipt.
        unsafe { deliver(address, u64::MAX) }
    })
}
