//! runtime.h ABI. Probe the pause deadline again after acquiring the compositor lock.
#![allow(
    unsafe_code,
    reason = "Compositor runtime state and native I/O callbacks"
)]

use crate::rings::{PAGE, PARAM_CAPACITY, VERTEX_CAPACITY};
#[cfg(feature = "comparison")]
use crate::runtime::Statistics;
#[cfg(not(feature = "comparison"))]
use crate::runtime::report::Report;
use crate::runtime::{self, Path, Startup};
use crate::submission::{Recovery, Slots};
#[cfg(feature = "comparison")]
use crate::{
    runtime::{Failure, Switches},
    schedule::{HeldClear, Status},
};
use core::ffi::{CStr, c_char, c_void};
#[cfg(not(feature = "comparison"))]
use core::sync::atomic::{AtomicBool, Ordering};

#[cfg(feature = "comparison")]
type Clock = unsafe extern "C" fn() -> u64;

#[cfg(not(feature = "comparison"))]
// SAFETY: The adapter owns the file and the attached client. Both calls are
// synchronous, use no queue storage and never retain a pointer.
unsafe extern "C" {
    fn pectin_ws_log_line(line: *const c_char);
    fn pectin_ws_client_info(version: &mut u32, qpus: &mut u32) -> bool;
}

#[cfg(not(feature = "comparison"))]
/// # Safety
/// Hold g_lock for the duration of the write to the current log.
pub(crate) unsafe fn log(message: Report) {
    // SAFETY: The message is terminated and the logger returns before it expires.
    unsafe { pectin_ws_log_line(message.text().as_ptr()) };
}

#[cfg(not(feature = "comparison"))]
/// # Safety
/// Hold g_lock. Only successful attachment can report Ready.
unsafe fn log_setup(status: Startup) {
    let message = match status {
        Startup::DeviceFailed => {
            Report::new(format_args!("mfws: device init failed - GPU path off"))
        }
        Startup::BuffersFailed => {
            Report::new(format_args!("mfws: BO allocation failed - GPU path off"))
        }
        Startup::Ready => {
            let (mut version, mut qpus) = (0, 0);
            // SAFETY: Only this branch has a live IOKit client to inspect.
            let asynchronous = unsafe { pectin_ws_client_info(&mut version, &mut qpus) };
            let api = if asynchronous { "v2-async" } else { "v1-sync" };
            Report::new(format_args!(
                "mfws: ready, V3D {}.{}, {qpus} QPUs, uAPI {api}",
                version / 10,
                version % 10
            ))
        }
    };
    // SAFETY: The startup operation retains the mutex through logging.
    unsafe { log(message) };
}

type Device = *mut c_void;
type Buffer = *mut c_void;

#[repr(C)]
pub(crate) struct Session {
    lock: unsafe extern "C" fn(),
    unlock: unsafe extern "C" fn(),
    environment: unsafe extern "C" fn() -> u8,
    #[cfg(feature = "comparison")]
    resumed: unsafe extern "C" fn(),
    recovery: *mut Recovery,
    #[cfg(feature = "comparison")]
    clock: Clock,
}

const _: () = {
    use core::mem::offset_of;
    assert!(align_of::<Session>() == 8);
    assert!(offset_of!(Session, lock) == 0 && offset_of!(Session, unlock) == 8);
    assert!(offset_of!(Session, environment) == 16);
    #[cfg(feature = "comparison")]
    assert!(offset_of!(Session, resumed) == 24 && offset_of!(Session, recovery) == 32);
    #[cfg(feature = "comparison")]
    assert!(offset_of!(Session, clock) == 40 && size_of::<Session>() == 48);
    #[cfg(not(feature = "comparison"))]
    assert!(offset_of!(Session, recovery) == 24 && size_of::<Session>() == 32);
};

impl Session {
    /// # Safety
    /// Enter without g_lock. Both operations must use the same native mutex.
    /// The body must neither unwind nor reenter or release the lock.
    pub(crate) unsafe fn locked<R>(&self, body: impl FnOnce() -> R) -> R {
        // SAFETY: The callbacks refer to the process-wide compositor mutex.
        unsafe { (self.lock)() };
        let result = body();
        // SAFETY: This thread owns the mutex until the body returns.
        unsafe { (self.unlock)() };
        result
    }

    /// # Safety
    /// The comparison must supply a synchronous monotonic clock that can
    /// be read both inside and outside g_lock.
    pub(crate) unsafe fn now_ns(&self) -> u64 {
        #[cfg(feature = "comparison")]
        // SAFETY: The script owns the clock throughout this operation.
        unsafe {
            (self.clock)()
        }
        #[cfg(not(feature = "comparison"))]
        crate::v3d::now_ns()
    }

    /// # Safety
    /// Enter without g_lock. The mutex guards recovery exclusively and
    /// the environment, clock and log callbacks cannot reenter the session.
    pub(crate) unsafe fn enabled(&self) -> bool {
        // SAFETY: Neither the environment reader nor the clock needs g_lock.
        let now = || unsafe { self.now_ns() };
        // SAFETY: The reader returns just the first byte of PECTIN_WS_GPU.
        match runtime::probe(|| unsafe { (self.environment)() }, now) {
            Path::Off => return false,
            Path::On => return true,
            Path::CheckResume => {}
        }
        // SAFETY: Only the lock holder may recheck and clear the pause. The
        // exclusive recovery borrow ends before logging and releasing g_lock.
        unsafe {
            self.locked(|| {
                if runtime::resume(&mut *self.recovery, now) {
                    #[cfg(feature = "comparison")]
                    (self.resumed)();
                    #[cfg(not(feature = "comparison"))]
                    log(Report::new(format_args!("mfws: GPU path on again")));
                }
            });
        }
        !runtime::dead()
    }
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply an unlocked session as required by Session::enabled.
// SAFETY: Unique runtime.h definition for the public availability probe.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ws_enabled(session: &Session) -> bool {
    // SAFETY: The native caller holds no compositor lock.
    unsafe { session.enabled() }
}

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
    #[cfg(feature = "comparison")]
    initialized: *mut bool,
    #[cfg(not(feature = "comparison"))]
    initialized: &'static AtomicBool,
    slots: *mut Slots,
    open_log: unsafe extern "C" fn(u32) -> *mut c_void,
    backend_log: unsafe extern "C" fn(*const c_char),
    #[cfg(feature = "comparison")]
    cache: unsafe extern "C" fn(bool),
    #[cfg(feature = "comparison")]
    report: unsafe extern "C" fn(Startup),
    #[cfg(feature = "comparison")]
    streams: unsafe extern "C" fn(i32) -> Streams,
    #[cfg(not(feature = "comparison"))]
    streams: *const crate::storage_ffi::StreamStorage,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Streams>() == 24 && align_of::<Streams>() == 8);
    assert!(offset_of!(Streams, compact) == 0 && offset_of!(Streams, vertex) == 8);
    assert!(offset_of!(Streams, params) == 16);
    #[cfg(not(feature = "comparison"))]
    assert!(size_of::<AtomicBool>() == 1 && align_of::<AtomicBool>() == 1);
    assert!(align_of::<Setup>() == 8);
    assert!(offset_of!(Setup, device) == 0 && offset_of!(Setup, client) == 8);
    assert!(offset_of!(Setup, initialized) == 16 && offset_of!(Setup, slots) == 24);
    assert!(offset_of!(Setup, open_log) == 32 && offset_of!(Setup, backend_log) == 40);
    #[cfg(feature = "comparison")]
    {
        assert!(offset_of!(Setup, cache) == 48 && offset_of!(Setup, report) == 56);
        assert!(offset_of!(Setup, streams) == 64 && size_of::<Setup>() == 72);
    }
    #[cfg(not(feature = "comparison"))]
    assert!(offset_of!(Setup, streams) == 48 && size_of::<Setup>() == 56);
};

impl Setup {
    #[cfg(not(feature = "comparison"))]
    pub(crate) fn started(&self) -> bool {
        self.initialized.load(Ordering::Relaxed)
    }

    /// # Safety
    /// Hold g_lock. The scripted flag is exclusive. Production callers
    /// may concurrently probe the same atomic byte before taking g_lock.
    unsafe fn mark_started(&self) {
        #[cfg(feature = "comparison")]
        // SAFETY: The comparison supplies its own locked plain bool.
        unsafe {
            *self.initialized = true;
        }
        #[cfg(not(feature = "comparison"))]
        self.initialized.store(true, Ordering::Relaxed);
    }

    /// # Safety
    /// Supply the locked, initialized device and a valid submission slot.
    /// Each pointer returned by streams must be writable, distinct and
    /// disjoint from the slot indices and device during all three allocations.
    unsafe fn allocate(&self, index: i32) -> bool {
        #[cfg(feature = "comparison")]
        // SAFETY: initialize visits only the live slots under the lock.
        let slot = unsafe { (self.streams)(index) };
        #[cfg(not(feature = "comparison"))]
        // SAFETY: Startup owns these disjoint outputs. Handle has the layout
        // of a nullable BO pointer. The queue indices remain exclusively
        // borrowed by initialize, so use its explicit index at startup.
        let slot = unsafe {
            let (slot, compact) = (*self.streams).at(index);
            Streams {
                compact: compact.cast(),
                vertex: (&raw mut (*slot).vertex).cast(),
                params: (&raw mut (*slot).params).cast(),
            }
        };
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
        #[cfg(feature = "comparison")]
        // SAFETY: The caller holds the scripted initialization lock.
        let started = unsafe { *self.initialized };
        #[cfg(not(feature = "comparison"))]
        let started = self.started();
        if started {
            return !runtime::dead();
        }
        // SAFETY: As in init_locked, publish the first attempt under g_lock
        // before opening the log, even if setup subsequently fails.
        unsafe { self.mark_started() };
        // SAFETY: The native owner retains the optional file and lends it to IOKit.
        let file = unsafe { (self.open_log)(connection) };
        runtime::initialize(
            // SAFETY: Neither the backend nor a logger accesses slot indices.
            unsafe { &mut *self.slots },
            // SAFETY: The client and device are live, disjoint and exclusive.
            || unsafe { crate::v3d::initialize_iokit(self.device, self.client, connection, file) },
            || {
                // SAFETY: Attachment succeeded. The user cache is best effort.
                unsafe {
                    let cached = crate::v3d::use_user_cache(self.device);
                    #[cfg(feature = "comparison")]
                    (self.cache)(cached);
                    #[cfg(not(feature = "comparison"))]
                    {
                        let state = if cached { "enabled" } else { "unavailable" };
                        log(Report::new(format_args!("mfws: disk cache {state}")));
                    }
                }
                true
            },
            // SAFETY: Only a successfully initialized device allocates streams.
            |slot| unsafe { self.allocate(slot) },
            // SAFETY: Native logging reads the initialized client on success only.
            Some(|status| unsafe {
                #[cfg(feature = "comparison")]
                (self.report)(status);
                #[cfg(not(feature = "comparison"))]
                log_setup(status);
            }),
        )
    }
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply the locked setup and borrowed connection as for Setup::initialize.
// SAFETY: The comparison hardware clear retains its own startup entry.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ws_initialize(setup: &Setup, connection: u32) -> bool {
    // SAFETY: The caller holds the compositor lock through initialization.
    unsafe { setup.initialize(connection) }
}

#[cfg(feature = "comparison")]
/// # Safety
/// The fixture must satisfy the same lock and storage contract as install_backend.
// SAFETY: Unique runtime.h definition. Native device storage stays opaque.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ws_install_backend(
    setup: &Setup,
    ops: *const c_void,
    backend: *mut c_void,
    log: *const c_char,
    directory: *const c_char,
) -> bool {
    // SAFETY: The fixture supplies the original inputs synchronously.
    unsafe { install_backend(setup, ops, backend, log, directory) }
}

#[cfg(any(
    feature = "standalone",
    feature = "comparison",
    feature = "compiler-test"
))]
/// # Safety
/// Supply the locked runtime.h setup and a live backend with no outstanding
/// jobs. The optional log and cache paths must be NUL-terminated. Keep the
/// backend and operations table live through teardown.
pub(crate) unsafe fn install_backend(
    setup: &Setup,
    ops: *const c_void,
    backend: *mut c_void,
    log: *const c_char,
    directory: *const c_char,
) -> bool {
    // SAFETY: The backend override publishes its attempt under g_lock.
    unsafe { setup.mark_started() };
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

#[cfg(feature = "comparison")]
/// # Safety
/// Supply synchronous callbacks that return the first environment byte
/// (zero for an absent variable) and monotonic nanoseconds without unwinding.
// SAFETY: Unique definition matching runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ws_probe(
    environment: unsafe extern "C" fn() -> u8,
    clock: Clock,
) -> Path {
    // SAFETY: The script lends a synchronous monotonic clock during this probe.
    let now = || unsafe { clock() };
    // SAFETY: The environment callback stays valid throughout this probe.
    runtime::probe(|| unsafe { environment() }, now)
}

#[cfg(feature = "comparison")]
/// # Safety
/// Lend recovery exclusively under g_lock. The clock must return monotonic
/// nanoseconds without unwinding or reentering the compositor.
// SAFETY: Unique definition matching runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ws_resume(recovery: &mut Recovery, clock: Clock) -> bool {
    // SAFETY: The scripted clock cannot access the borrowed recovery.
    let now = || unsafe { clock() };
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

#[cfg(feature = "comparison")]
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

#[cfg(feature = "comparison")]
// SAFETY: Unique runtime.h definition returning a snapshot by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_ws_statistics() -> Statistics {
    runtime::statistics()
}

#[cfg(not(feature = "comparison"))]
// SAFETY: The adapter retains its own static copy of this checked text record.
#[unsafe(no_mangle)]
extern "C" fn pectin_ws_statistics() -> Report {
    let statistics = runtime::statistics();
    statistics.report(runtime::dead())
}
