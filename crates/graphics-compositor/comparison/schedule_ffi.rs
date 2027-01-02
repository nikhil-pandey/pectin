//! Borrow held clears and pending slots for the native pool comparison.
#![allow(
    unsafe_code,
    reason = "Private schedule.h exports and borrowed pool state"
)]

use crate::schedule::{self, HeldClear, Pass, Pending, Status};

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
