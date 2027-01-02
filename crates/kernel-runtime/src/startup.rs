//! Startup decisions from kernel/runtime/root_search.cpp at 164adca9.
#![forbid(unsafe_code)]

use core::sync::atomic::{AtomicBool, Ordering};

/// Consume the single discovery attempt before the native boot argument query.
pub fn take_discovery(pending: &AtomicBool) -> bool {
    pending.swap(false, Ordering::Relaxed)
}

pub fn board_enabled(present: bool, enabled: i32) -> bool {
    present && enabled == 1
}

pub struct RootActions {
    pub report_media: bool,
    pub publish_uuid: bool,
    pub start_services: bool,
}

pub fn root_actions(has_name: bool, capacity: u32, status: i32) -> RootActions {
    // Even a failed lookup can supply a disk name for store verification.
    let report_media = has_name && capacity != 0;
    let selected = status == 0;
    RootActions {
        report_media,
        publish_uuid: report_media && selected,
        start_services: selected,
    }
}

// display::ScanoutResult values checked by display_bcm2712.cpp.
const OK: u32 = 0;
const UNAVAILABLE: u32 = 1;
const BAD_STATE: u32 = 3;

pub fn scanout_target(result: u32, success: i32, not_ready: i32, busy: i32, error: i32) -> i32 {
    match result {
        OK => success,
        UNAVAILABLE => not_ready,
        BAD_STATE => busy,
        _ => error, // Includes kBusy, distinct from a pending flip (kBadState).
    }
}

pub fn scanout_flip(result: u32) -> bool {
    result == OK
}
