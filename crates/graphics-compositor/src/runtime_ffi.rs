//! runtime.h ABI. Only native code reads the clock, environment and files,
//! and it rechecks the pause deadline after acquiring the compositor lock.
#![allow(
    unsafe_code,
    reason = "Compositor runtime state and native I/O callbacks"
)]

use crate::runtime::{self, Failure, Path, Statistics, Switches};
use crate::schedule::{HeldClear, Status};
use crate::submission::Recovery;
use core::ffi::{CStr, c_char};

type Clock = unsafe extern "C" fn() -> u64;

/// # Safety
/// Supply synchronous callbacks that return the first environment byte
/// (zero for an absent variable) and monotonic nanoseconds without unwinding.
// SAFETY: Unique definition matching runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ws_probe(
    environment: unsafe extern "C" fn() -> u8,
    clock: Clock,
) -> Path {
    // SAFETY: Both callbacks are valid on this thread throughout the probe.
    runtime::probe(|| unsafe { environment() }, || unsafe { clock() })
}

/// # Safety
/// Lend recovery exclusively under g_lock. The clock must return monotonic
/// nanoseconds without unwinding or reentering the compositor.
// SAFETY: Unique definition matching runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ws_resume(recovery: &mut Recovery, clock: Clock) -> bool {
    // SAFETY: The synchronous clock cannot access the borrowed recovery.
    runtime::resume(recovery, || unsafe { clock() })
}

/// # Safety
/// Exclusively lend the disjoint recovery state and held clear under g_lock.
// SAFETY: Unique definition matching runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ws_failure(
    recovery: &mut Recovery,
    held: &mut HeldClear,
    now: u64,
) -> Failure {
    runtime::failure(recovery, held, now)
}

/// # Safety
/// Lend initialized switch storage exclusively under g_lock. The word must
/// be a separate, nonempty, NUL-terminated switch name. The synchronous reader may write
/// up to capacity bytes, may not retain the pointer, reenter or unwind.
// SAFETY: Unique definition matching runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ws_off(
    switches: &mut Switches,
    now: u64,
    word: *const c_char,
    read: unsafe extern "C" fn(*mut u8, usize),
) -> bool {
    // SAFETY: mfws_off passes a NUL-terminated literal from its calling site.
    let word = unsafe { CStr::from_ptr(word) }.to_bytes();
    switches.off(now, word, |bytes| {
        // SAFETY: This exclusive, initialized slice stays live for the read.
        unsafe { read(bytes.as_mut_ptr(), bytes.len()) }
    })
}

// SAFETY: Unique runtime.h definition. All shared flags are atomic.
#[unsafe(no_mangle)]
extern "C" fn pectin_ws_dead() -> bool {
    runtime::dead()
}

// SAFETY: Unique runtime.h definition. All shared flags are atomic.
#[unsafe(no_mangle)]
extern "C" fn pectin_ws_force_backend() {
    runtime::force_backend()
}

// SAFETY: Unique runtime.h definition. All shared flags are atomic.
#[unsafe(no_mangle)]
extern "C" fn pectin_ws_backend_ready(ready: bool) {
    runtime::backend_ready(ready)
}

// SAFETY: Unique runtime.h definition taking the vertex count by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_ws_drawn(vertices: u32, clear: bool) {
    runtime::drawn(vertices, clear)
}

// SAFETY: Unique runtime.h definition taking the schedule status by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_ws_end_encoding(status: Status) -> bool {
    runtime::end_encoding(status)
}

// SAFETY: Unique runtime.h definition returning the diagnostic number by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_ws_log_decline() -> u32 {
    runtime::log_decline()
}

// SAFETY: Unique runtime.h definition. No borrowed state crosses the ABI.
#[unsafe(no_mangle)]
extern "C" fn pectin_ws_declined() {
    runtime::declined()
}

// SAFETY: Unique runtime.h definition taking both timestamps by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_ws_elapsed(start: u64, end: u64, waiting: bool) {
    runtime::elapsed(start, end, waiting)
}

// SAFETY: Unique runtime.h definition returning a snapshot by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_ws_statistics() -> Statistics {
    runtime::statistics()
}
