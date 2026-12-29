//! Temporary borrows of locked compositor state. Native submissions start
//! only after the borrow ends, including when one submission forces another.
#![allow(
    unsafe_code,
    reason = "Private schedule.h exports and native handle array"
)]

use crate::schedule::{
    self, ClearPass, Flush, HeldClear, Pass, Pending, Status, Switch, Taken, Target,
};

/// # Safety
/// Lend the initialized held-clear state exclusively under g_lock.
// SAFETY: Sole definition matching schedule.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_begin_clear(
    held: &mut HeldClear,
    handle: u32,
    generation: u64,
    same: bool,
    load: bool,
) -> Pass {
    held.begin(handle, generation, same, load)
}

/// # Safety
/// Lend initialized held-clear storage under g_lock and, if active, count
/// readable handles for this call. The list may be null at zero length.
// SAFETY: Sole definition matching schedule.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_needs_clear(
    held: &HeldClear,
    handle: u32,
    same: bool,
    reads: *const u32,
    count: u32,
) -> bool {
    if !held.active {
        return false;
    }
    let reads = if count == 0 {
        &[]
    } else {
        // SAFETY: mfws_flush_for supplies the caller's handle list and
        // draw_locked supplies at most two entries of its local array.
        unsafe { core::slice::from_raw_parts(reads, count as usize) }
    };
    held.needed(handle, same, reads)
}

/// # Safety
/// Lend the held clear exclusively and a disjoint initialized open color
/// (or null) under g_lock. No references outlive the call.
// SAFETY: Sole definition matching schedule.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_take_clear(
    held: &mut HeldClear,
    dead: bool,
    same: bool,
    open: Option<&[f32; 4]>,
) -> Taken {
    held.take(dead, same, open)
}

// SAFETY: Unique by-value export matching schedule.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_switch_target(target: Target) -> Switch {
    target.switch()
}

// SAFETY: Unique by-value export matching schedule.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_clear_pass(active: bool, draws: u32, same: bool) -> ClearPass {
    schedule::clear_pass(active, draws, same)
}

// SAFETY: Unique by-value export matching schedule.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_flush_plan(request: u32, asynchronous: bool) -> Flush {
    schedule::flush(request, asynchronous)
}

/// # Safety
/// Lend all NSUB initialized pending flags immutably under g_lock.
// SAFETY: Sole definition matching schedule.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_schedule_status(
    slots: &Pending,
    active: bool,
    parked: bool,
    held: bool,
    dead: bool,
) -> Status {
    schedule::status(slots, active, parked, held, dead)
}
