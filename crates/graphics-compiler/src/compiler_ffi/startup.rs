//! The compiler and its fixtures share one locked device, scratch buffer
//! and pending queue. These slots stay at their original addresses until exit.
use super::{fopen, getenv};
use crate::compiler;
use crate::pass_ffi::pending::Pending;
use core::ffi::{c_char, c_int, c_void};
use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicPtr, Ordering};
use pectin_graphics_layout::transfer::Buffer;
use pectin_graphics_v3d::compiler as v3d;
use pectin_graphics_v3d::compositor::{ClientStorage, DeviceStorage};

pub(crate) struct State {
    pub(crate) device: *mut c_void,
    pub(super) scratch: *mut *mut Buffer,
    initialized: *mut bool,
    pub(crate) ready: *mut bool,
    pub(crate) client: *mut *mut c_void,
    pub(crate) iokit: *mut c_void,
    pub(crate) queue: v3d::RenderQueue,
}

// SAFETY: The table contains immutable process-lifetime addresses only.
// Dereferencing a slot requires the compiler lock or exclusive startup
// ownership. A published device is retained through all worker joins.
unsafe impl Sync for State {}

// A fixture can supply its own backend. Keep the active client separate
// from the default storage so the queue observes changes under the lock.
static mut DEVICE: MaybeUninit<DeviceStorage> = MaybeUninit::zeroed();
static mut IOKIT: MaybeUninit<ClientStorage> = MaybeUninit::zeroed();
static mut CLIENT: *mut c_void = core::ptr::null_mut();
static mut SCRATCH: *mut Buffer = core::ptr::null_mut();
static mut INITIALIZED: bool = false;
static mut READY: bool = false;

static STATE: State = State {
    device: (&raw mut DEVICE).cast(),
    scratch: &raw mut SCRATCH,
    initialized: &raw mut INITIALIZED,
    ready: &raw mut READY,
    client: &raw mut CLIENT,
    iokit: (&raw mut IOKIT).cast(),
    queue: v3d::RenderQueue::new((&raw mut DEVICE).cast(), &raw const CLIENT),
};

// SAFETY: The SDK provides the process-wide mutex initializer. Borrow only
// its address and use the same checked layout as the render pipeline.
unsafe extern "C" {
    static mut pectin_compiler_lock: crate::render_ffi::Mutex;
    pub(crate) fn pthread_mutex_lock(lock: *mut c_void) -> c_int;
    pub(crate) fn pthread_mutex_unlock(lock: *mut c_void) -> c_int;
}

// MFCS_LOG is opened under the compiler lock and never closed. Workers
// and Metal can report errors without taking that lock.
static STREAM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

pub(crate) fn stream() -> *mut c_void {
    STREAM.load(Ordering::Acquire)
}

// SAFETY: stdio.h uses a borrowed FILE pointer. Each caller must supply
// the promoted arguments matching its literal format string.
unsafe extern "C" {
    pub(crate) fn fprintf(file: *mut c_void, format: *const c_char, ...) -> c_int;
    fn fputc(byte: c_int, file: *mut c_void) -> c_int;
    fn fflush(file: *mut c_void) -> c_int;
}

/// # Safety
/// Use the live MFCS_LOG stream passed to fprintf for the current line.
pub(crate) unsafe fn finish_line(file: *mut c_void) {
    // SAFETY: The caller holds a process-lifetime stream. Preserve the
    // separate newline and flush, including after a formatting failure.
    unsafe {
        fputc(b'\n'.into(), file);
        fflush(file);
    }
}

// Keep variadic formatting at each typed call site. The caller's unsafe
// block covers the promoted arguments, borrowed names and error buffers.
macro_rules! log {
    ($format:literal $(, $arg:expr)* $(,)?) => {{
        let file = $crate::compiler_ffi::startup::stream();
        if !file.is_null() {
            $crate::compiler_ffi::startup::fprintf(file, $format.as_ptr() $(, $arg)*);
            $crate::compiler_ffi::startup::finish_line(file);
        }
    }};
}
pub(crate) use log;

/// # Safety
/// Metal lends a terminated diagnostic until the write completes.
// SAFETY: Sole implementation of the failure logger in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_log_failure(what: *const c_char) {
    // SAFETY: The borrowed diagnostic matches the sole string conversion.
    unsafe { log!(c"mfcs: FAILED: %s", what) };
}

pub(crate) fn state() -> &'static State {
    &STATE
}

/// Pass allocation starts before locking and retains the lock through
/// several callbacks. The raw mutex pointer keeps its owner on this thread.
#[must_use]
pub(crate) struct Lock(*mut c_void);

impl Drop for Lock {
    fn drop(&mut self) {
        // SAFETY: Only the thread that acquired this mutex can drop the lock.
        unsafe { pthread_mutex_unlock(self.0) };
    }
}

/// # Safety
/// Enter without the compiler lock. End all exclusive borrows of compiler
/// state before dropping the returned lock. Never reenter the mutex.
pub(crate) unsafe fn acquire() -> Lock {
    let mutex = (&raw mut pectin_compiler_lock).cast();
    // SAFETY: The mutex is statically initialized and the caller enters unlocked.
    unsafe { pthread_mutex_lock(mutex) };
    Lock(mutex)
}

/// # Safety
/// Enter without the compiler lock. Do not unwind, reenter the lock or
/// retain an exclusive borrow of compiler state beyond the closure.
pub(crate) unsafe fn locked<T>(work: impl FnOnce(&State) -> T) -> T {
    // SAFETY: The caller enters unlocked and releases all borrows on return.
    let _lock = unsafe { acquire() };
    work(state())
}

/// # Safety
/// Enter without the compiler lock. Keep the Metal connection live for
/// the lifetime of the device and the environment stable during startup.
// SAFETY: Sole production startup entry declared by mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_init(connection: u32) -> c_int {
    // SAFETY: The borrowed connection uses the native IOKit storage.
    unsafe { locked(|state| initialize(state, connection, None)) }.into()
}

#[cfg(any(native_pipeline_test, native_mfcs_test))]
/// # Safety
/// Enter unlocked with a matched operations table and backend that remain
/// live while the compiler uses them. Keep the old device live through reset.
pub(crate) unsafe fn initialize_backend(
    ops: *const c_void,
    backend: *mut c_void,
) -> Option<core::ptr::NonNull<c_void>> {
    // SAFETY: The fixture owns the process-wide backend and does not reenter
    // initialization while pending jobs and cached shadows are released.
    unsafe {
        locked(|state| {
            if initialize(state, 0, Some((ops, backend))) {
                core::ptr::NonNull::new(state.device)
            } else {
                None
            }
        })
    }
}

#[cfg(any(native_mfcs_test, native_config_test))]
/// # Safety
/// Enter without the compiler lock and retain the device through the call.
pub(crate) unsafe fn set_cache_directory(directory: &core::ffi::CStr) -> bool {
    // SAFETY: The lock protects the ready flag. The device copies the
    // terminated directory name before returning.
    unsafe {
        locked(|state| *state.ready && v3d::set_cache_directory(state.device, directory.as_ptr()))
    }
}

/// # Safety
/// Hold the compiler lock over the device, pending queue, status flags and
/// slots for the scratch BO, diagnostic stream and active IOKit client.
/// Supply either a matching backend and immutable operations table or a
/// borrowed IOKit connection. Keep the selected backend live through teardown.
unsafe fn initialize(
    setup: &State,
    connection: u32,
    supplied: Option<(*const c_void, *mut c_void)>,
) -> bool {
    let iokit = v3d::iokit_operations();
    let (ops, backend) = supplied.unwrap_or((iokit, setup.iokit));
    // SAFETY: Both flags have static storage and are protected by the lock.
    let (initialized, ready) = unsafe { (*setup.initialized, *setup.ready) };
    compiler::initialize(
        supplied.is_some(),
        initialized,
        ready,
        || {
            // SAFETY: The old device remains live through the drain and all
            // shadow releases. No new work can enter under the compiler lock.
            let pending = unsafe { Pending::locked(&setup.queue) };
            pending.drain();
            pending.cache().clear();
        },
        || {
            // SAFETY: The lock protects the slots throughout setup. Consume
            // getenv's C string immediately and keep a successful stream open.
            // The caller owns any explicitly supplied connection.
            let ok = unsafe {
                *setup.initialized = true;
                if stream().is_null() {
                    let path = getenv(c"MFCS_LOG".as_ptr());
                    if !path.is_null() {
                        STREAM.store(fopen(path, c"a".as_ptr()), Ordering::Release);
                    }
                }
                *setup.client = if ops == iokit {
                    backend
                } else {
                    core::ptr::null_mut()
                };
                if supplied.is_some() {
                    v3d::initialize(setup.device, ops, backend)
                } else {
                    v3d::initialize_iokit(setup.device, backend, connection, stream())
                }
            };
            if !ok {
                return false;
            }
            // SAFETY: The new device owns this mapped BO. Preserve its slot
            // even if mapping failed, as in finish_init_locked.
            unsafe {
                let bo = v3d::create_buffer(
                    setup.device,
                    compiler::SCRATCH_BYTES,
                    c"mfcs_scratch",
                    true,
                )
                .cast::<pectin_graphics_layout::transfer::Buffer>();
                *setup.scratch = bo;
                if bo.is_null() || (*bo).map.is_null() {
                    log!(c"mfcs: scratch BO allocation failed");
                    return false;
                }
            }
            true
        },
        |ok| {
            // SAFETY: The compiler lock still protects the status slot. The
            // logger consumes an unsigned connection and a terminated string.
            unsafe {
                *setup.ready = ok;
                if supplied.is_none() {
                    let status = if ok { c"ready" } else { c"failed" };
                    log!(c"mfcs: init conn 0x%x -> %s", connection, status.as_ptr(),);
                }
            }
        },
        || {
            // SAFETY: The borrowed device is ready and retains its own copy
            // of the directory. The logger consumes a static C string.
            unsafe {
                let status = if v3d::use_user_cache(setup.device) {
                    c"enabled"
                } else {
                    c"unavailable"
                };
                log!(c"mfcs: disk cache %s", status.as_ptr());
            }
        },
    )
}
