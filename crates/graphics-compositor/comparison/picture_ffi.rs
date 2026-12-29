//! Native draw records and the compositor's locked history.
#![allow(
    unsafe_code,
    reason = "Private C exports and exclusive access to the locked picture history"
)]

use crate::picture::{self, Drawn};

// SAFETY: Unique by-value export matching picture.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_picture_start(surface_id: u32, width: u32, height: u32) -> u64 {
    picture::start(surface_id, width, height)
}

// SAFETY: Unique by-value export matching picture.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_picture_eligible(
    hash: u64,
    clear: bool,
    parts: u32,
    failed: bool,
    before: u64,
    after: u64,
) -> bool {
    picture::eligible(hash, clear, parts, failed, before, after)
}

// SAFETY: Unique by-value export matching picture.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_picture_source(
    big: bool,
    staged: bool,
    second_plane: bool,
    clean_generation: bool,
) -> bool {
    picture::source(big, staged, second_plane, clean_generation)
}

/// # Safety
/// history is the exclusively borrowed, initialized 256-entry g_drawn array.
/// The caller holds g_lock for the entire operation.
// SAFETY: Unique export matching picture.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_picture_record(
    history: *mut [Drawn; 256],
    handle: u32,
    hash: u64,
    before: u64,
    after: u64,
) -> bool {
    // SAFETY: g_drawn is static and lent exclusively under the compositor lock.
    picture::record(unsafe { &mut *history }, handle, hash, before, after)
}
