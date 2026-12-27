//! Borrowed native job queries and the compositor's locked sync history.
#![allow(unsafe_code, reason = "Private C exports and borrowed native job data")]

use crate::batch::{self, Batch, Content, SurfaceRef, SyncHistory};
use core::ffi::c_void;

// SAFETY: Unique by-value export matching batch.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_same_memory(a: SurfaceRef, b: SurfaceRef) -> bool {
    a.aliases(b)
}

// SAFETY: Unique by-value export matching batch.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_can_park(state: Batch, size: u64, pixels: u64) -> bool {
    state.can_park(size, pixels)
}

/// # Safety
/// The caller holds g_lock, supplies count initialized references (null allowed
/// at zero) and keeps both native objects valid for the read-only callbacks.
/// The area callback accepts a missing area. Neither callback retains pointers.
// SAFETY: Unique export matching batch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_lets_pass(
    target: SurfaceRef,
    twin: u32,
    dst: SurfaceRef,
    reads: *const SurfaceRef,
    count: u32,
    job: *const c_void,
    area: *const c_void,
    batch_reads: unsafe extern "C" fn(*const c_void, SurfaceRef) -> bool,
    untouched: unsafe extern "C" fn(*const c_void, *const c_void) -> bool,
) -> bool {
    let inputs = if count == 0 {
        &[]
    } else {
        // SAFETY: The initialized read list stays live and immutable for the call.
        unsafe { core::slice::from_raw_parts(reads, count as usize) }
    };
    batch::lets_pass(
        target,
        twin,
        dst,
        inputs,
        // SAFETY: The caller's query reads the locked batch synchronously.
        || unsafe { batch_reads(job, dst) },
        // SAFETY: Both arguments belong to this call, including a possible null area.
        || unsafe { untouched(job, area) },
    )
}

/// # Safety
/// The caller lends the initialized sync history under g_lock.
// SAFETY: Unique export matching batch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_synced_at(history: *const SyncHistory, content: Content) -> bool {
    // SAFETY: Locked static storage initialized by C.
    unsafe { &*history }.contains(content)
}

/// # Safety
/// The caller exclusively lends zero-initialized or previously updated history under g_lock.
// SAFETY: Unique export matching batch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_synced_record(
    history: *mut SyncHistory,
    content: Content,
    no_sync: bool,
    dst: u32,
) {
    // SAFETY: C holds the lock and grants exclusive access until return.
    unsafe { &mut *history }.record(content, no_sync, dst);
}
