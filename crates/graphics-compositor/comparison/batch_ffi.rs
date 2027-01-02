//! Borrow the compositor's locked sync history for the drawing comparison.
#![allow(unsafe_code, reason = "Borrowed native sync history in batch.h")]

use crate::batch::{Content, SyncHistory};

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
