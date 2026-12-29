//! runtime.h ABI. Only native code reads the clock, environment and files,
//! and it rechecks the pause deadline after acquiring the compositor lock.
#![allow(
    unsafe_code,
    reason = "Compositor runtime state and native I/O callbacks"
)]

use crate::runtime::{self, Path, Startup, Statistics, Switches};
use crate::submission::{Recovery, Slots};
#[cfg(feature = "comparison")]
use crate::{
    runtime::Failure,
    schedule::{HeldClear, Status},
};
use core::ffi::{CStr, c_char, c_void};

type Clock = unsafe extern "C" fn() -> u64;

type Device = *mut c_void;

#[repr(C)]
struct Setup {
    device: Device,
    initialize: unsafe extern "C" fn(Device, *const c_void, *mut c_void) -> bool,
    cache: unsafe extern "C" fn(Device, *const c_char) -> bool,
    allocate: unsafe extern "C" fn(i32) -> bool,
    report: Option<unsafe extern "C" fn(Startup)>,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Setup>() == 40 && align_of::<Setup>() == 8);
    assert!(offset_of!(Setup, device) == 0 && offset_of!(Setup, initialize) == 8);
    assert!(offset_of!(Setup, cache) == 16 && offset_of!(Setup, allocate) == 24);
    assert!(offset_of!(Setup, report) == 32);
};

/// # Safety
/// Supply the locked runtime.h setup, initialized slot indices and a live
/// native backend. The optional cache path is a NUL-terminated string.
/// The synchronous callbacks leave the indices exclusively on loan.
// SAFETY: Unique runtime.h definition. Native device storage stays opaque.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ws_initialize(
    setup: Setup,
    slots: &mut Slots,
    attached: bool,
    ops: *const c_void,
    backend: *mut c_void,
    directory: *const c_char,
) -> bool {
    runtime::initialize(
        slots,
        // SAFETY: Device and backend match mf_device_init upon attachment.
        || attached && unsafe { (setup.initialize)(setup.device, ops, backend) },
        // SAFETY: Cache configuration runs only on a live device. The
        // production adapter accepts null to select the user's cache.
        || unsafe { (setup.cache)(setup.device, directory) },
        // SAFETY: initialize visits each native submission slot at most once.
        |slot| unsafe { (setup.allocate)(slot) },
        setup.report.map(|report| {
            // SAFETY: A production diagnostic consumes only the result code.
            move |status| unsafe { report(status) }
        }),
    )
}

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

#[cfg(feature = "comparison")]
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

#[cfg(feature = "comparison")]
// SAFETY: Unique runtime.h definition. All shared flags are atomic.
#[unsafe(no_mangle)]
extern "C" fn pectin_ws_backend_ready(ready: bool) {
    runtime::backend_ready(ready)
}

#[cfg(feature = "comparison")]
// SAFETY: Unique runtime.h definition taking the vertex count by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_ws_drawn(vertices: u32, clear: bool) {
    runtime::drawn(vertices, clear)
}

#[cfg(feature = "comparison")]
// SAFETY: Unique runtime.h definition taking the schedule status by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_ws_end_encoding(status: Status) -> bool {
    runtime::end_encoding(status)
}

#[cfg(feature = "comparison")]
// SAFETY: Unique runtime.h definition returning the diagnostic number by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_ws_log_decline() -> u32 {
    runtime::log_decline()
}

#[cfg(feature = "comparison")]
// SAFETY: Unique runtime.h definition. No borrowed state crosses the ABI.
#[unsafe(no_mangle)]
extern "C" fn pectin_ws_declined() {
    runtime::declined()
}

#[cfg(feature = "comparison")]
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
