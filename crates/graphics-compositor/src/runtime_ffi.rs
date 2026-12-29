//! runtime.h ABI. Probe the pause deadline again after acquiring the compositor lock.
#![allow(
    unsafe_code,
    reason = "Compositor runtime state and native I/O callbacks"
)]

use crate::rings::{PAGE, PARAM_CAPACITY, VERTEX_CAPACITY};
use crate::runtime::{self, Path, Startup, Statistics};
use crate::submission::{Recovery, Slots};
#[cfg(feature = "comparison")]
use crate::{
    runtime::{Failure, Switches},
    schedule::{HeldClear, Status},
};
use core::ffi::{CStr, c_char, c_void};

#[cfg(feature = "comparison")]
type Clock = unsafe extern "C" fn() -> u64;

type Device = *mut c_void;
type Buffer = *mut c_void;

#[repr(C)]
struct Streams {
    compact: *mut Buffer,
    vertex: *mut Buffer,
    params: *mut Buffer,
}

#[repr(C)]
pub(crate) struct Setup {
    device: Device,
    client: *mut c_void,
    initialized: *mut bool,
    slots: *mut Slots,
    open_log: unsafe extern "C" fn(u32) -> *mut c_void,
    backend_log: unsafe extern "C" fn(*const c_char),
    cache: unsafe extern "C" fn(bool),
    report: unsafe extern "C" fn(Startup),
    streams: unsafe extern "C" fn(i32) -> Streams,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Streams>() == 24 && align_of::<Streams>() == 8);
    assert!(offset_of!(Streams, compact) == 0 && offset_of!(Streams, vertex) == 8);
    assert!(offset_of!(Streams, params) == 16);
    assert!(size_of::<Setup>() == 72 && align_of::<Setup>() == 8);
    assert!(offset_of!(Setup, device) == 0 && offset_of!(Setup, client) == 8);
    assert!(offset_of!(Setup, initialized) == 16 && offset_of!(Setup, slots) == 24);
    assert!(offset_of!(Setup, open_log) == 32 && offset_of!(Setup, backend_log) == 40);
    assert!(offset_of!(Setup, cache) == 48 && offset_of!(Setup, report) == 56);
    assert!(offset_of!(Setup, streams) == 64);
};

impl Setup {
    /// # Safety
    /// Supply the locked, initialized device and a valid submission slot.
    /// Each pointer returned by streams must be writable, distinct and
    /// disjoint from the slot indices and device during all three allocations.
    unsafe fn allocate(&self, index: i32) -> bool {
        // SAFETY: initialize visits only the live slots under the lock.
        let slot = unsafe { (self.streams)(index) };
        let allocate = |out: *mut Buffer, bytes, name: &CStr| {
            // SAFETY: The live backend supplies a mapped BO or null. Publish
            // each result immediately into the corresponding exclusive slot.
            let bo = unsafe { crate::v3d::create_buffer(self.device, bytes, name, true) };
            // SAFETY: Only the three disjoint outputs of streams reach here.
            unsafe { out.write(bo) };
            !bo.is_null()
        };
        // Attempt every allocation in this slot even if an earlier one failed.
        let compact = allocate(slot.compact, PAGE, c"draw_streams");
        let vertex = allocate(slot.vertex, VERTEX_CAPACITY, c"mfws_vb");
        let params = allocate(slot.params, PARAM_CAPACITY, c"mfws_params");
        compact && vertex && params
    }

    /// # Safety
    /// Hold g_lock and supply the runtime.h resources. No live queue borrow
    /// may overlap this call. Retain a first connection through device teardown.
    pub(crate) unsafe fn initialize(&self, connection: u32) -> bool {
        // SAFETY: The compositor owns this flag under g_lock. As in init_locked,
        // publish the first attempt before opening the log, even if it fails.
        unsafe {
            if *self.initialized {
                return !runtime::dead();
            }
            *self.initialized = true;
        }
        // SAFETY: The native owner retains the optional file and lends it to IOKit.
        let log = unsafe { (self.open_log)(connection) };
        runtime::initialize(
            // SAFETY: Neither the backend nor a logger accesses slot indices.
            unsafe { &mut *self.slots },
            // SAFETY: The client and device are live, disjoint and exclusive.
            || unsafe { crate::v3d::initialize_iokit(self.device, self.client, connection, log) },
            || {
                // SAFETY: Attachment succeeded. The user cache is best effort.
                unsafe { (self.cache)(crate::v3d::use_user_cache(self.device)) };
                true
            },
            // SAFETY: Only a successfully initialized device allocates streams.
            |slot| unsafe { self.allocate(slot) },
            // SAFETY: Native logging reads the initialized client on success only.
            Some(|status| unsafe { (self.report)(status) }),
        )
    }
}

/// # Safety
/// Supply the locked setup and borrowed connection as for Setup::initialize.
// SAFETY: Unique runtime.h entry for hardware clears. Draws call initialize directly.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ws_initialize(setup: &Setup, connection: u32) -> bool {
    // SAFETY: The caller holds the compositor lock through initialization.
    unsafe { setup.initialize(connection) }
}

/// # Safety
/// Supply the locked runtime.h setup and a live backend with no outstanding
/// jobs. The optional log and cache paths must be NUL-terminated. Keep the
/// backend and operations table live through teardown.
// SAFETY: Unique runtime.h definition. Native device storage stays opaque.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ws_install_backend(
    setup: &Setup,
    ops: *const c_void,
    backend: *mut c_void,
    log: *const c_char,
    directory: *const c_char,
) -> bool {
    // SAFETY: The backend override owns this flag under the compositor lock.
    unsafe { *setup.initialized = true };
    runtime::force_backend();
    // SAFETY: The native logger opens the optional file before device setup.
    unsafe { (setup.backend_log)(log) };
    runtime::initialize(
        // SAFETY: No backend callback accesses the queue's slot indices.
        unsafe { &mut *setup.slots },
        // SAFETY: The supplied backend matches the live operations table.
        || unsafe { crate::v3d::initialize(setup.device, ops, backend) },
        || {
            if directory.is_null() {
                return true;
            }
            // SAFETY: A non-null directory is terminated and the device is live.
            unsafe { crate::v3d::set_cache_directory(setup.device, directory) }
        },
        // SAFETY: Only a successfully configured device allocates streams.
        |slot| unsafe { setup.allocate(slot) },
        None::<fn(Startup)>,
    )
}

/// # Safety
/// Supply synchronous callbacks that return the first environment byte
/// (zero for an absent variable) and monotonic nanoseconds without unwinding.
// SAFETY: Unique definition matching runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ws_probe(
    environment: unsafe extern "C" fn() -> u8,
    #[cfg(feature = "comparison")] clock: Clock,
) -> Path {
    #[cfg(feature = "comparison")]
    // SAFETY: The script lends a synchronous monotonic clock during this probe.
    let now = || unsafe { clock() };
    #[cfg(not(feature = "comparison"))]
    let now = crate::v3d::now_ns;
    // SAFETY: The environment callback stays valid throughout this probe.
    runtime::probe(|| unsafe { environment() }, now)
}

/// # Safety
/// Lend recovery exclusively under g_lock. The clock must return monotonic
/// nanoseconds without unwinding or reentering the compositor.
// SAFETY: Unique definition matching runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ws_resume(
    recovery: &mut Recovery,
    #[cfg(feature = "comparison")] clock: Clock,
) -> bool {
    #[cfg(feature = "comparison")]
    // SAFETY: The scripted clock cannot access the borrowed recovery.
    let now = || unsafe { clock() };
    #[cfg(not(feature = "comparison"))]
    let now = crate::v3d::now_ns;
    runtime::resume(recovery, now)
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

#[cfg(feature = "comparison")]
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

#[cfg(feature = "comparison")]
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
