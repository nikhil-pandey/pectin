//! runtime.h ABI. Probe the pause deadline again after acquiring the compositor lock.
#![allow(
    unsafe_code,
    reason = "Compositor runtime state, pthread lock and native file access"
)]

use crate::rings::{PAGE, PARAM_CAPACITY, VERTEX_CAPACITY};
use crate::runtime::report::Report;
use crate::runtime::{self, Path, Startup};
use crate::submission::{Recovery, Slots};
use core::ffi::{CStr, c_char, c_int, c_void};
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

#[cfg(all(target_vendor = "apple", not(test)))]
mod draws;

// Setup publishes a process-lifetime stream. The encoder can report its
// draw counts without the compositor lock, including during first setup.
static LOG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

// SAFETY: The adapter owns the native mutex. Keep
// pthread_mutex_t and FILE opaque and pass stdio.h its original handles.
unsafe extern "C" {
    fn fprintf(file: *mut c_void, format: *const c_char, ...) -> c_int;
    fn fputc(byte: c_int, file: *mut c_void) -> c_int;
    fn fflush(file: *mut c_void) -> c_int;
    // Darwin's _stdio.h selects the extension entry in the native renderer.
    #[cfg_attr(target_os = "macos", link_name = "fopen$DARWIN_EXTSN")]
    fn fopen(path: *const c_char, mode: *const c_char) -> *mut c_void;
    fn fread(bytes: *mut u8, size: usize, count: usize, file: *mut c_void) -> usize;
    fn fclose(file: *mut c_void) -> c_int;
    fn pthread_mutex_lock(lock: *mut c_void) -> c_int;
    fn pthread_mutex_unlock(lock: *mut c_void) -> c_int;
    fn getenv(name: *const c_char) -> *const c_char;
}

pub(crate) fn read_switches(path: &CStr, bytes: &mut [u8]) {
    // SAFETY: Both strings are terminated. The file is private to this
    // refresh and fread writes at most the supplied slice length.
    unsafe {
        let file = fopen(path.as_ptr(), c"r".as_ptr());
        if !file.is_null() {
            fread(bytes.as_mut_ptr(), 1, bytes.len(), file);
            fclose(file);
        }
    }
}

fn gpu_environment() -> u8 {
    // SAFETY: The name is terminated. Read only the first byte of the
    // stable startup environment before making any further library calls.
    unsafe {
        let value = getenv(c"PECTIN_WS_GPU".as_ptr()).cast::<u8>();
        if value.is_null() { 0 } else { *value }
    }
}

/// # Safety
/// Hold g_lock for the duration of the write to the current log.
pub(crate) unsafe fn log(message: Report) {
    // SAFETY: The caller holds the log lock through formatting.
    unsafe { log_line(message.text()) };
}

/// # Safety
/// Hold g_lock for the duration of the write to the current log.
pub(crate) unsafe fn log_line(message: &CStr) {
    if let Some(file) = log_file() {
        // SAFETY: The stream remains open for the process lifetime. The sole
        // %s argument is terminated and lives through the call.
        unsafe {
            fprintf(file, c"%s".as_ptr(), message.as_ptr());
            finish_line(file);
        }
    }
}

fn log_file() -> Option<*mut c_void> {
    let file = LOG.load(Ordering::Acquire);
    (!file.is_null()).then_some(file)
}

/// # Safety
/// Supply an open, writable FILE returned by log_file.
unsafe fn finish_line(file: *mut c_void) {
    // SAFETY: The logger keeps the same open FILE for the entire line.
    unsafe {
        fputc(i32::from(b'\n'), file);
        fflush(file);
    }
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
    assert!(offset_of!(Setup, streams) == 32);
    assert!(size_of::<Setup>() == 40);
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
        // SAFETY: Publish the optional file under g_lock before logging.
        // Both the diagnostic writer and IOKit retain it for process life.
        let file = unsafe {
            let file = fopen(c"/private/tmp/mfws.log".as_ptr(), c"a".as_ptr());
            LOG.store(file, Ordering::Release);
            log(Report::new(format_args!(
                "mfws: init (conn 0x{connection:x})"
            )));
            file
        };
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
    // SAFETY: The fixture supplies an optional terminated path and owns the
    // logger exclusively. As in production the file outlives device setup.
    unsafe {
        LOG.store(
            if log.is_null() {
                core::ptr::null_mut()
            } else {
                fopen(log, c"w".as_ptr())
            },
            Ordering::Release,
        );
    }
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

#[cfg(any(native_window_test, all(target_vendor = "apple", not(test))))]
pub(crate) fn statistics() -> Report {
    let statistics = runtime::statistics();
    statistics.report(runtime::dead())
}
