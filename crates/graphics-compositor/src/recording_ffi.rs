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
