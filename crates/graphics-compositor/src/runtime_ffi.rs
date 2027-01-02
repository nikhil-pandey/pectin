//! runtime.h ABI. Probe the pause deadline again after acquiring the compositor lock.
#![allow(
    unsafe_code,
    reason = "Compositor runtime state and native I/O callbacks"
)]

use crate::rings::{PAGE, PARAM_CAPACITY, VERTEX_CAPACITY};
use crate::runtime::report::Report;
use crate::runtime::{self, Path, Startup};
use crate::submission::{Recovery, Slots};
use core::ffi::{CStr, c_char, c_int, c_void};
use core::sync::atomic::{AtomicBool, Ordering};

// SAFETY: The adapter owns the file and the native mutex. The logger uses
// no queue storage. pthread.h and stdlib.h lend their pointers synchronously.
unsafe extern "C" {
    fn pectin_ws_log_line(line: *const c_char);
    fn pthread_mutex_lock(lock: *mut c_void) -> c_int;
    fn pthread_mutex_unlock(lock: *mut c_void) -> c_int;
    fn getenv(name: *const c_char) -> *const c_char;
}

fn gpu_environment() -> u8 {
    // SAFETY: The name is terminated. Read only the first byte of the
    // stable startup environment before making any further library calls.
    unsafe {
        let value = getenv(c"PECTIN_WS_GPU".as_ptr());
        if value.is_null() { 0 } else { *value as u8 }
    }
}

/// # Safety
/// Hold g_lock for the duration of the write to the current log.
pub(crate) unsafe fn log(message: Report) {
    // SAFETY: The message is terminated and the logger returns before it expires.
    unsafe { pectin_ws_log_line(message.text().as_ptr()) };
}

/// # Safety
/// Hold g_lock. Only successful attachment can report Ready.
unsafe fn log_setup(status: Startup, client: *const c_void) {
    let message = match status {
        Startup::DeviceFailed => {
            Report::new(format_args!("mfws: device init failed - GPU path off"))
        }
        Startup::BuffersFailed => {
            Report::new(format_args!("mfws: BO allocation failed - GPU path off"))
        }
        Startup::Ready => {
            // SAFETY: Only this branch has a live IOKit client to inspect.
            let (version, qpus, asynchronous) = unsafe { crate::v3d::client_info(client) };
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
    lock: *mut c_void,
    recovery: *mut Recovery,
}

const _: () = {
    use core::mem::offset_of;
    assert!(align_of::<Session>() == 8 && size_of::<Session>() == 16);
    assert!(offset_of!(Session, lock) == 0 && offset_of!(Session, recovery) == 8);
};

impl Session {
    /// # Safety
    /// Enter without g_lock. Supply the process-lifetime native mutex.
    /// The body must neither unwind nor reenter or release the lock.
    pub(crate) unsafe fn locked<R>(&self, body: impl FnOnce() -> R) -> R {
        // SAFETY: The adapter supplies a statically initialized pthread mutex.
        unsafe { pthread_mutex_lock(self.lock) };
        let result = body();
        // SAFETY: This thread owns the mutex until the body returns.
        unsafe { pthread_mutex_unlock(self.lock) };
        result
    }

    /// # Safety
    /// Enter without g_lock. The mutex guards recovery exclusively and
    /// the logger cannot reenter the session.
    pub(crate) unsafe fn enabled(&self) -> bool {
        match runtime::probe(gpu_environment, crate::now_ns) {
            Path::Off => return false,
            Path::On => return true,
            Path::CheckResume => {}
        }
        // SAFETY: Only the lock holder may recheck and clear the pause. The
        // exclusive recovery borrow ends before logging and releasing g_lock.
        unsafe {
            self.locked(|| {
                if runtime::resume(&mut *self.recovery, crate::now_ns) {
                    log(Report::new(format_args!("mfws: GPU path on again")));
                }
            });
        }
        !runtime::dead()
    }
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
    initialized: &'static AtomicBool,
    slots: *mut Slots,
    open_log: unsafe extern "C" fn(u32) -> *mut c_void,
    backend_log: unsafe extern "C" fn(*const c_char),
    streams: *const crate::storage_ffi::StreamStorage,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Streams>() == 24 && align_of::<Streams>() == 8);
    assert!(offset_of!(Streams, compact) == 0 && offset_of!(Streams, vertex) == 8);
    assert!(offset_of!(Streams, params) == 16);
    assert!(size_of::<AtomicBool>() == 1 && align_of::<AtomicBool>() == 1);
    assert!(align_of::<Setup>() == 8);
    assert!(offset_of!(Setup, device) == 0 && offset_of!(Setup, client) == 8);
    assert!(offset_of!(Setup, initialized) == 16 && offset_of!(Setup, slots) == 24);
    assert!(offset_of!(Setup, open_log) == 32 && offset_of!(Setup, backend_log) == 40);
    assert!(offset_of!(Setup, streams) == 48 && size_of::<Setup>() == 56);
};

impl Setup {
    pub(crate) fn started(&self) -> bool {
        self.initialized.load(Ordering::Relaxed)
    }

    // Publish under g_lock. A concurrent client may probe the same
    // atomic byte before taking the lock.
    fn mark_started(&self) {
        self.initialized.store(true, Ordering::Relaxed);
    }

    /// # Safety
    /// Supply the locked, initialized device and a valid submission slot.
    /// Each pointer returned by streams must be writable, distinct and
    /// disjoint from the slot indices and device during all three allocations.
    unsafe fn allocate(&self, index: i32) -> bool {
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
        let started = self.started();
        if started {
            return !runtime::dead();
        }
        // Publish the first attempt before opening the log, even on failure.
        self.mark_started();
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
                    {
                        let state = if cached { "enabled" } else { "unavailable" };
                        log(Report::new(format_args!("mfws: disk cache {state}")));
                    }
                }
                true
            },
            // SAFETY: Only a successfully initialized device allocates streams.
            |slot| unsafe { self.allocate(slot) },
            // SAFETY: Startup logging reads the initialized client on success only.
            Some(|status| unsafe { log_setup(status, self.client) }),
        )
    }
}

#[cfg(any(native_failure_test, native_window_test, native_shared_jobs))]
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
    setup.mark_started();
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
/// Serialize calls and finish reading the returned string before the next
/// report. The WindowServer diagnostic consumes it in the same log call.
// SAFETY: The mfws.h entry returns a pointer to process-lifetime storage.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfws_stats() -> *const c_char {
    static mut TEXT: core::mem::MaybeUninit<Report> = core::mem::MaybeUninit::uninit();
    let output = (&raw mut TEXT).cast::<Report>();
    // SAFETY: The caller has finished consuming the previous report.
    unsafe { output.write(statistics()) };
    output.cast()
}

pub(crate) fn statistics() -> Report {
    let statistics = runtime::statistics();
    statistics.report(runtime::dead())
}
