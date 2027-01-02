//! Native device lifetime, callback and instrumentation boundary.
#![cfg_attr(
    all(test, not(native_device_test)),
    allow(
        dead_code,
        reason = "only the device workload exercises all frame recorders"
    )
)]
#![allow(
    unsafe_code,
    reason = "mfv3d.h lends caller-owned devices and transfers C allocations through backend callbacks"
)]

use crate::abi::{BackendOps, Buffer, Device, DeviceInfo};
use crate::device::report::TimedEvent;
use crate::device::{Counters, Trace, copy_name, page_aligned, report};
#[cfg(any(not(test), native_device_test))]
use crate::{device::Pass, job::render::Job};
use core::ffi::{CStr, c_char, c_int, c_ulong, c_void};
use core::mem::{offset_of, size_of, zeroed};
use core::ptr::null_mut;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

type Ioctl = unsafe extern "C" fn(c_int, c_ulong, *mut c_void) -> c_int;

#[repr(C)]
struct GetParam {
    param: u32,
    pad: u32,
    value: u64,
}

const _: () = {
    assert!(size_of::<GetParam>() == 16 && offset_of!(GetParam, value) == 8);
};

// SAFETY: Darwin stdio.h defines stderr as __stderrp. Linux exposes stderr directly.
// Borrow the FILE only for synchronous output.
unsafe extern "C" {
    #[cfg_attr(target_os = "macos", link_name = "__stderrp")]
    #[cfg_attr(not(target_os = "macos"), link_name = "stderr")]
    pub(crate) static mut STDERR: *mut c_void;
}

// SAFETY: LP64 libSystem and libc. The adapter verifies the mutex
// storage, clock identifiers, errno constants and Mesa ioctl value.
unsafe extern "C" {
    fn calloc(count: usize, size: usize) -> *mut c_void;
    fn free(ptr: *mut c_void);
    safe fn abort() -> !;
    fn pthread_mutex_lock(mutex: *mut c_void) -> c_int;
    fn pthread_mutex_unlock(mutex: *mut c_void) -> c_int;
    pub(crate) static pectin_v3d_get_param: c_ulong;
    #[cfg_attr(target_os = "macos", link_name = "__error")]
    #[cfg_attr(not(target_os = "macos"), link_name = "__errno_location")]
    pub(crate) fn errno_slot() -> *mut c_int;
    #[cfg(target_os = "macos")]
    fn clock_gettime_nsec_np(clock: c_int) -> u64;
}

// SAFETY: Mesa 26.3.2 broadcom/{common/v3d_device_info,compiler/v3d_compiler}.h,
// and compiler/glsl_types.h. The native adapter checks the DeviceInfo layout.
unsafe extern "C" {
    fn v3d_get_device_info(fd: c_int, info: *mut DeviceInfo, ioctl: Ioctl) -> bool;
}

// SAFETY: The production compiler and type singleton use the Mesa declarations above.
#[cfg(not(test))]
unsafe extern "C" {
    fn glsl_type_singleton_init_or_ref();
    fn v3d_compiler_init(info: *const DeviceInfo, max_inline_buffers: u32) -> *const c_void;
}

#[cfg(test)]
#[path = "device_test/compiler.rs"]
pub(crate) mod compiler;
#[cfg(test)]
use compiler::{
    free_cache, glsl_type_singleton_decref, glsl_type_singleton_init_or_ref, v3d_compiler_free,
    v3d_compiler_init,
};

// Darwin's PTHREAD_MUTEX_INITIALIZER stores the signature followed by
// 56 zero bytes. The Linux default mutex starts entirely zeroed. Allow
// room for every host and never copy a mutex after construction.
type Mutex = [u64; 8];
#[cfg(target_os = "macos")]
const INITIAL_LOCK: Mutex = [0x32aaaba7, 0, 0, 0, 0, 0, 0, 0];
#[cfg(not(target_os = "macos"))]
const INITIAL_LOCK: Mutex = [0; 8];

pub(crate) enum Lock {
    Probe,
    Buffers,
    Performance,
    Report,
    #[cfg(not(native_device_test))]
    Writers,
}

impl Lock {
    pub(crate) fn with<R>(self, run: impl FnOnce() -> R) -> R {
        static mut PROBE: Mutex = INITIAL_LOCK;
        static mut BUFFERS: Mutex = INITIAL_LOCK;
        static mut PERFORMANCE: Mutex = INITIAL_LOCK;
        static mut REPORT: Mutex = INITIAL_LOCK;
        #[cfg(not(native_device_test))]
        static mut WRITERS: Mutex = INITIAL_LOCK;

        let mutex = match self {
            Self::Probe => &raw mut PROBE,
            Self::Buffers => &raw mut BUFFERS,
            Self::Performance => &raw mut PERFORMANCE,
            Self::Report => &raw mut REPORT,
            #[cfg(not(native_device_test))]
            Self::Writers => &raw mut WRITERS,
        }
        .cast();
        // SAFETY: Only pthreads reads or writes these stationary mutexes.
        // Never enter a critical section without exclusive access to its state.
        if unsafe { pthread_mutex_lock(mutex) } != 0 {
            abort();
        }
        let result = run();
        // SAFETY: This thread acquired the same mutex above and still owns it.
        if unsafe { pthread_mutex_unlock(mutex) } != 0 {
            abort();
        }
        result
    }
}

// Mesa's callback has no context argument. Lock::Probe makes probing exclusive
// and synchronous. Mesa never retains the callback or uses it during teardown.
static INITIALIZING: AtomicPtr<Device> = AtomicPtr::new(null_mut());

/// # Safety
/// During probing, run on the initializing thread. For a GET_PARAM request
/// lend an exclusive drm_v3d_get_param with an initialized param field.
// SAFETY: Also exported to the drmIoctl shim in compat/include/xf86drm.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_drm_ioctl(fd: c_int, request: c_ulong, arg: *mut c_void) -> c_int {
    // SAFETY: Forward the borrowed Mesa request through the synchronous callback.
    unsafe { device_ioctl(fd, request, arg) }
}

fn ioctl_error(unsupported: bool) -> c_int {
    const ENOTTY: c_int = 25;
    const EINVAL: c_int = 22;
    // SAFETY: The writable errno slot belongs to this thread alone.
    unsafe { *errno_slot() = if unsupported { ENOTTY } else { EINVAL } };
    -1
}

/// # Safety
/// During a probe, GET_PARAM needs the exclusive, initialized Mesa request.
pub(crate) unsafe fn device_ioctl(_fd: c_int, request: c_ulong, arg: *mut c_void) -> c_int {
    let dev = INITIALIZING.load(Ordering::Relaxed);
    // SAFETY: This constant is initialized by the platform's DRM_IOWR macro.
    if request != unsafe { pectin_v3d_get_param } || dev.is_null() {
        return ioctl_error(true);
    }
    // SAFETY: Device initialization keeps the table and backend alive during the probe.
    let (ops, backend) = unsafe { (&*(*dev).ops, (*dev).backend) };
    let query = arg.cast::<GetParam>();
    let value = if let Some(builtin) = ops.builtin() {
        // SAFETY: The static table identifies the immutable backend registers.
        let Some(value) = (unsafe { (builtin.param)(backend, (*query).param) }) else {
            return ioctl_error(false);
        };
        value
    } else {
        let Some(get_param) = ops.get_param else {
            return ioctl_error(true);
        };
        let mut value = 0;
        // SAFETY: The request determines the arg layout. The native backend
        // borrows a separate writable slot and may leave it untouched on error.
        if !unsafe { get_param(backend, (*query).param, &mut value) } {
            return ioctl_error(false);
        }
        value
    };
    // SAFETY: The caller supplied the output field. Never overwrite it on error.
    unsafe { (*query).value = value };
    0
}

/// # Safety
/// Supply aligned exclusive device storage, a matching immutable operations
/// table and a live backend through teardown. Callbacks must honor mfv3d.h
/// and may not reenter device initialization.
pub(crate) unsafe fn initialize(
    dev: *mut Device,
    ops: *const BackendOps,
    backend: *mut c_void,
) -> bool {
    // SAFETY: All device fields accept zero. The native sizeof includes the
    // entire Mesa record, whose alignment is supported by calloc.
    let info = unsafe {
        dev.write_bytes(0, 1);
        (*dev).ops = ops;
        (*dev).backend = backend;
        (*dev).devinfo = calloc(1, size_of::<DeviceInfo>()).cast();
        (*dev).devinfo
    };
    if info.is_null() {
        return false;
    }
    let ok = Lock::Probe.with(|| {
        INITIALIZING.store(dev, Ordering::Relaxed);
        // SAFETY: The exclusive record and context live through all ioctl calls.
        let ok = unsafe { v3d_get_device_info(-1, info, pectin_drm_ioctl) };
        INITIALIZING.store(null_mut(), Ordering::Relaxed);
        ok
    });
    // SAFETY: On success Mesa filled the checked device record above.
    if !ok || unsafe { (*info).version } != 71 {
        // SAFETY: No compiler or other user has acquired the allocation.
        unsafe {
            free(info.cast());
            (*dev).devinfo = null_mut();
        }
        return false;
    }
    // SAFETY: Mesa has populated this device. Its singleton reference and
    // info survive until finish even if compiler creation returns null.
    // Metal uses real UBOs, so request zero inline uniform buffers.
    unsafe {
        // Mesa enables draw index records from V3D 7.1 revision 10.
        (*dev).has_draw_index_record = (*info).at_least(71, 10);
        glsl_type_singleton_init_or_ref();
        (*dev).compiler = v3d_compiler_init(info, 0);
        !(*dev).compiler.is_null()
    }
}

/// # Safety
/// Finish a successfully initialized device and its GLSL reference exactly
/// once, after all jobs retire and before closing the backend. All compiler
/// use must have ended. Do not call on the cache's dispatch queue.
#[cfg(any(
    test,
    all(feature = "compiler-test", feature = "hosted"),
    feature = "diagnostic",
    native_byte_dot,
    native_command_list,
    native_prepared_test
))]
pub(crate) unsafe fn finish(dev: *mut Device) {
    #[cfg(not(test))]
    use crate::shader::free_cache;

    // SAFETY: Mesa's compiler and GLSL references belong to this device.
    #[cfg(not(test))]
    unsafe extern "C" {
        fn glsl_type_singleton_decref();
        fn v3d_compiler_free(compiler: *const c_void);
    }

    // SAFETY: The device owns the scratch buffers and cache. Neither the
    // compiler nor its device info may be freed before these are released.
    unsafe {
        release_buffer(dev, (*dev).csd_shared_bo);
        release_buffer(dev, (*dev).csd_unif_bo);
        free_cache(dev);
        if !(*dev).compiler.is_null() {
            v3d_compiler_free((*dev).compiler);
        }
        glsl_type_singleton_decref();
        free((*dev).devinfo.cast());
        dev.write_bytes(0, 1);
    }
}

/// # Safety
/// Lend a live device with immutable ops and backend fields and an optional
/// readable C name. Allocation callbacks must return an initialized mf_bo
/// on success and retain no allocation or borrowed name on failure.
pub(crate) unsafe fn allocate_buffer(
    dev: *mut Device,
    size: u32,
    name: *const c_char,
    need_map: bool,
) -> *mut Buffer {
    // SAFETY: calloc provides aligned, zero-initialized storage for one mf_bo.
    let bo = unsafe { calloc(1, size_of::<Buffer>()) }.cast::<Buffer>();
    if bo.is_null() {
        return null_mut();
    }
    let size = page_aligned(size);
    let ok = Lock::Buffers.with(|| {
        // SAFETY: Read only the immutable fields, since the shader cache and
        // scratch buffers can be used concurrently. The lock serializes the
        // backend's allocation bookkeeping. The callback borrows the new BO.
        unsafe {
            let ops = &*(*dev).ops;
            let backend = (*dev).backend;
            if let Some(builtin) = ops.builtin() {
                (builtin.allocate)(backend, size, need_map, bo)
            } else if let Some(allocate) = ops.bo_alloc_ex {
                allocate(backend, size, name, need_map, bo)
            } else {
                ops.bo_alloc
                    .is_some_and(|allocate| allocate(backend, size, name, bo))
            }
        }
    });
    if !ok {
        // SAFETY: The backend retained nothing and the caller has no pointer yet.
        unsafe { free(bo.cast()) };
        return null_mut();
    }
    if !name.is_null() {
        // SAFETY: The name remains readable and disjoint from the new BO.
        unsafe { copy_name(&mut (*bo).name, CStr::from_ptr(name)) };
    }
    bo
}

/// # Safety
/// Supply null or return a live BO to its originating device with a bo_free
/// callback. All CPU, backend and GPU uses must have completed.
pub(crate) unsafe fn release_buffer(dev: *mut Device, bo: *mut Buffer) {
    if bo.is_null() {
        return;
    }
    Lock::Buffers.with(|| {
        // SAFETY: The originating backend gets the BO exclusively and releases
        // its mapping while allocation bookkeeping is serialized.
        unsafe {
            let ops = &*(*dev).ops;
            if let Some(builtin) = ops.builtin() {
                (builtin.release)((*dev).backend, bo);
            } else if let Some(release) = ops.bo_free {
                release((*dev).backend, bo);
            } else {
                abort();
            }
        }
    });
    // SAFETY: The callback consumed the mapping. The wrapper came from calloc.
    unsafe { free(bo.cast()) };
}

/// Seconds and nanoseconds from CLOCK_MONOTONIC. Keep the full pair for
/// signed elapsed-time differences and fractional millisecond measurements.
#[cfg(any(not(native_device_test), not(target_os = "macos")))]
pub fn monotonic() -> [i64; 2] {
    #[repr(C)]
    #[derive(Default)]
    struct Timespec {
        sec: i64,
        nsec: i64,
    }
    #[cfg(target_os = "macos")]
    const CLOCK_MONOTONIC: c_int = 6;
    #[cfg(not(target_os = "macos"))]
    const CLOCK_MONOTONIC: c_int = 1;
    // SAFETY: The adapter checks LP64 timespec as two consecutive longs.
    unsafe extern "C" {
        fn clock_gettime(clock: c_int, time: *mut Timespec) -> c_int;
    }
    let mut time = Timespec::default();
    // SAFETY: The output remains exclusive until the synchronous call returns.
    unsafe { clock_gettime(CLOCK_MONOTONIC, &raw mut time) };
    [time.sec, time.nsec]
}

pub fn now_ns() -> u64 {
    #[cfg(target_os = "macos")]
    {
        const CLOCK_UPTIME_RAW: c_int = 8;
        // SAFETY: Darwin reports uptime directly in nanoseconds. Uptime
        // and the monotonic queue clock account for sleep differently.
        unsafe { clock_gettime_nsec_np(CLOCK_UPTIME_RAW) }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let [sec, nsec] = monotonic();
        (sec as u64)
            .wrapping_mul(1_000_000_000)
            .wrapping_add(nsec as u64)
    }
}

struct Frame {
    counters: Counters,
    trace: Trace,
}

// SAFETY: Frame consists only of integers, Wrapping integers and byte arrays.
// A zero trace length denotes an empty trace. Access is confined to with_frame.
static mut FRAME: Frame = unsafe { zeroed() };
static TRACING: AtomicBool = AtomicBool::new(false);

fn with_frame<R>(f: impl FnOnce(&mut Frame) -> R) -> R {
    Lock::Performance.with(|| {
        let frame = &raw mut FRAME;
        // SAFETY: The lock guarantees exclusive access. The closure cannot
        // return a borrow, and no formatter is called while this lock is held.
        f(unsafe { &mut *frame })
    })
}

// The renderer, the native compositor and the scripted workloads update
// one frame under the performance lock.
macro_rules! recorder {
    ($helper:ident($($arg:ident : $ty:ty),*) => $record:ident) => {
        pub fn $helper($($arg: $ty),*) {
            with_frame(|frame| frame.counters.$record($($arg),*));
        }
    };
}

recorder!(record_setup(air: u64, variant: u64) => setup);
recorder!(record_shadow_hit() => shadow_hit);
recorder!(record_shadow_miss() => shadow_miss);
recorder!(record_compile(compiler: u64, total: u64, cached: bool,
    disk_hit: bool, disk_attempt: bool, stored: bool) => compile);
recorder!(record_kcall(kind: u32, ns: u64, gpu_us: u64) => kcall);
recorder!(record_job(target: u64, render: u64, load: c_int) => job);
recorder!(record_mfws(ns: u64) => mfws);
recorder!(record_latency(ns: u64) => latency);
recorder!(record_sync(ns: u64, bytes: u64, skipped_bytes: u64, calls: u32, skipped: u32) => sync);
recorder!(record_scanout(ns: u64, slot: c_int, flags: [c_int; 7]) => scanout);

// SAFETY: mfcs.h exposes the same counters to Metal.
#[unsafe(no_mangle)]
extern "C" fn mfcs_perf_add_sync(
    ns: u64,
    bytes: u64,
    skipped_bytes: u64,
    calls: u32,
    skipped: u32,
) {
    record_sync(ns, bytes, skipped_bytes, calls, skipped);
}

// SAFETY: graphics/compiler/mfcs.h declares these flags as C ints.
#[unsafe(no_mangle)]
extern "C" fn mfcs_perf_scanout(
    ns: u64,
    slot: c_int,
    fresh: c_int,
    full: c_int,
    fused: c_int,
    same_source: c_int,
    other_slot: c_int,
    lost: c_int,
    remapped: c_int,
) {
    record_scanout(
        ns,
        slot,
        [fresh, full, fused, same_source, other_slot, lost, remapped],
    );
}

// Format outside the lock. Each event and each counter update takes its
// own turn under the performance lock, just as for the native recorders.
fn trace_timing(event: TimedEvent<'_>, ns: u64) {
    if tracing() {
        let mut bytes = [0; 160];
        let event = event.format(ns, &mut bytes);
        with_frame(|frame| frame.trace.append(event));
    }
}

pub fn record_compute(ns: u64, name: Option<&CStr>) {
    trace_timing(TimedEvent::Compute(name), ns);
    with_frame(|frame| frame.counters.csd(ns, name));
}

pub fn record_shadow_tfu(ns: u64) {
    trace_timing(TimedEvent::ShadowTfu, ns);
    with_frame(|frame| frame.counters.shadow_tfu(ns));
}

/// # Safety
/// Keep the current job and its draw count stable under the compiler
/// lock or with exclusive encoder ownership before submission.
#[cfg(not(test))]
pub unsafe fn job_draw_count(job: *const c_void) -> u32 {
    // SAFETY: The count is initialized before any draw can be recorded.
    unsafe { (*job.cast::<Job>()).draw_count }
}

/// # Safety
/// Retain the unsubmitted job with a stable bounding-box mode.
#[cfg(not(test))]
pub unsafe fn job_bbox_only(job: *const c_void) -> bool {
    // SAFETY: The encoder configures the mode before recording any draw.
    unsafe { (*job.cast::<Job>()).render_bbox_only }
}

/// # Safety
/// Lend the job's coverage state exclusively before submission.
#[cfg(not(test))]
pub unsafe fn set_job_tile_cover(job: *mut c_void, enabled: bool) {
    // SAFETY: Only this encoder can publish or discard precise coverage.
    unsafe { (*job.cast::<Job>()).tile_cover = enabled };
}

/// # Safety
/// Keep the locked recording alive through the diagnostic snapshot.
#[cfg(not(test))]
pub unsafe fn job_buffer_count(job: *const c_void) -> u32 {
    // SAFETY: Encoding failures retain the count of registered buffers.
    unsafe { (*job.cast::<Job>()).bo_count }
}

/// # Safety
/// Keep the job and its first target alive under the compiler lock.
/// An empty attachment has a zeroed slot and a null buffer.
#[cfg(not(test))]
pub unsafe fn job_first_target(
    job: *const c_void,
) -> *const pectin_graphics_layout::transfer::RenderTarget {
    // SAFETY: The job owns all eight slots regardless of the active count.
    unsafe { &raw const (*job.cast::<Job>()).rt[0] }
}

/// # Safety
/// Supply a completed or queued partial store with stable damage bounds.
#[cfg(not(test))]
pub unsafe fn job_store_bounds(job: *const c_void) -> [i32; 4] {
    // SAFETY: Only the encoder updates this region before publication.
    unsafe { (*job.cast::<Job>()).store_bounds.coordinates() }
}

/// # Safety
/// Keep the submitted job and its depth and stencil attachments live.
#[cfg(not(test))]
pub unsafe fn job_aspects(
    job: *const c_void,
) -> [pectin_graphics_layout::transfer::DepthTarget; 2] {
    // SAFETY: The submitted pair remains stable through publication, even
    // if the compositor is updating the pass receipt on a different thread.
    unsafe { (*job.cast::<Job>()).zs }
}

/// # Safety
/// Supply a completed coverage update and retain exclusive encoder
/// ownership of the job or hold the compiler lock.
#[cfg(not(test))]
pub unsafe fn job_bounds(job: *const c_void) -> [u32; 4] {
    let job = job.cast::<Job>();
    // SAFETY: The caller retains the job with a stable clip union.
    unsafe { [(*job).bb_x0, (*job).bb_y0, (*job).bb_x1, (*job).bb_y1] }
}

/// # Safety
/// Lend a successfully encoded final job with a live first render target.
#[cfg(not(test))]
pub unsafe fn job_tiles(job: *const c_void) -> (u32, u32, u32) {
    let job = job.cast::<Job>();
    // SAFETY: Encoding published the tile counters and target load action.
    unsafe { ((*job).rt[0].load, (*job).perf_st_emit, (*job).perf_st_grid) }
}

/// # Safety
/// Lend null or a retained mf_job. A pending job keeps its first target
/// live, and a successful job has initialized command lists.
#[cfg(any(not(test), native_device_test))]
pub unsafe fn record_render_pass(ns: u64, job: *const c_void, reason: u32, pending: u32) {
    let job = job.cast::<Job>();
    with_frame(|frame| {
        let mut pass = Pass::default();
        if !job.is_null() {
            // SAFETY: Read only the initialized fields. A queued job retains
            // its first render target even when encoding failed.
            if pending != 0 {
                // SAFETY: The retained BO's surface identifier is stable.
                unsafe {
                    let bo = (*job).rt[0].surf.bo;
                    pass.has_surface = !bo.is_null() && (*bo).surface_id != 0;
                }
            }
            // SAFETY: The caller lends the list metadata for a successful job.
            unsafe {
                if !(*job).failed {
                    pass.valid = true;
                    pass.bcl = (*job).bcl.offset();
                    pass.indirect = (*job).indirect.offset();
                    pass.rcl = (*job).rcl.offset();
                    pass.emit = (*job).perf_st_emit;
                    pass.grid = (*job).perf_st_grid;
                }
            }
        }
        frame.counters.render_pass(ns, pass, reason, pending);
    });
}

pub fn record_flush(caller: usize, ns: u64, had_work: bool) {
    with_frame(|frame| frame.counters.flush(ns));
    if had_work {
        trace_timing(TimedEvent::Flush, ns);
        with_frame(|frame| frame.counters.flush_work(caller, ns));
    }
}

pub fn tracing() -> bool {
    TRACING.load(Ordering::Relaxed)
}

pub(crate) fn set_tracing(on: bool) {
    TRACING.store(on, Ordering::Relaxed);
}

// SAFETY: stdio.h. Each recorder supplies a constant format with matching
// C argument types and writes only to the borrowed event buffer.
unsafe extern "C" {
    pub(crate) fn snprintf(out: *mut c_char, capacity: usize, format: *const c_char, ...) -> c_int;
}

pub(crate) fn trace_event(format: impl FnOnce(*mut c_char, usize) -> c_int) {
    if !tracing() {
        return;
    }
    let mut event = [0_u8; 160];
    let length = format(event.as_mut_ptr().cast(), event.len());
    if length > 0 {
        // snprintf returns the untruncated byte count, including embedded
        // NULs but excluding the final terminator.
        append_trace(&event[..(length as usize).min(event.len() - 1)]);
    }
}

// SAFETY: graphics/metal/device.m passes the texture and heap fields by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_trace_heap(
    width: c_ulong,
    height: c_ulong,
    format: c_ulong,
    reused: bool,
    kept: u32,
    megabytes: c_ulong,
) {
    let kind = c_int::from(if reused { b'r' } else { b'n' });
    // SAFETY: Each %lu receives an unsigned long, %c an int and %u an unsigned int.
    trace_event(|out, cap| unsafe {
        snprintf(
            out,
            cap,
            c"H%lux%lu/f%lu/%c/k%u/m%lu".as_ptr(),
            width,
            height,
            format,
            kind,
            kept,
            megabytes,
        )
    });
}

/// # Safety
/// The Metal plug-in lends a terminated fragment function name for the call.
// SAFETY: Matches the window trace declaration in graphics/metal/device.m.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_trace_window(
    mirrors: u32,
    width: u32,
    height: u32,
    fragment: *const c_char,
) {
    // SAFETY: The first three fields are unsigned ints. The caller lends the %s bytes.
    trace_event(|out, cap| unsafe {
        snprintf(
            out,
            cap,
            c"W%x/%ux%u/%s".as_ptr(),
            mirrors,
            width,
            height,
            fragment,
        )
    });
}

/// # Safety
/// The Metal plug-in lends a terminated specialization string for the call.
// SAFETY: Matches the specialization trace declaration in graphics/metal/device.m.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_trace_specialization(spec: *const c_char) {
    // SAFETY: The caller lends the %s bytes until formatting completes.
    trace_event(|out, cap| unsafe { snprintf(out, cap, c"S%s".as_ptr(), spec) });
}

/// Accept the bytes that fit in the native 160-byte event including its NUL.
pub fn append_trace(event: &[u8]) {
    let event = &event[..event.len().min(159)];
    if !event.is_empty() {
        with_frame(|frame| frame.trace.append(event));
    }
}

/// # Safety
/// Supply exclusive writable storage for cap bytes or null for zero capacity.
#[cfg(native_device_test)]
pub(crate) unsafe fn take_trace(out: *mut u8, cap: usize) -> usize {
    with_frame(|frame| {
        let bytes = frame.trace.take(cap);
        if cap != 0 {
            // SAFETY: take reserved a byte for NUL and the locked source
            // cannot overlap the caller's storage. No output bytes are read.
            unsafe {
                out.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
                out.add(bytes.len()).write(0);
            }
        }
        bytes.len()
    })
}

/// # Safety
/// Supply null or a disjoint writable record. Preserve padding in native
/// snapshots because the device workload compares the full representation.
pub(crate) unsafe fn take_counters(out: *mut Counters) {
    with_frame(|frame| {
        // SAFETY: All counters accept zero bits. Copy from the locked frame
        // into disjoint output before resetting, leaving the trace untouched.
        unsafe {
            if !out.is_null() {
                out.copy_from_nonoverlapping(&frame.counters, 1);
            }
            frame.counters = zeroed();
        }
    })
}

#[repr(C)]
struct FrameIo {
    enabled: extern "C" fn() -> bool,
    open: extern "C" fn() -> c_int,
    close: extern "C" fn(c_int) -> c_int,
    write: unsafe extern "C" fn(c_int, *const u8, usize),
    sample: unsafe extern "C" fn(u64, *mut bool) -> report::Times,
    offset: extern "C" fn(usize) -> usize,
}

const _: () = assert!(size_of::<FrameIo>() == 48 && offset_of!(FrameIo, offset) == 40);

impl report::Output for FrameIo {
    fn enabled(&self) -> bool {
        (self.enabled)()
    }

    fn open(&self) -> i32 {
        (self.open)()
    }

    fn close(&self, fd: i32) {
        (self.close)(fd);
    }

    fn write(&self, fd: i32, bytes: &[u8]) {
        // SAFETY: perf_write borrows only this initialized slice until write returns.
        unsafe { (self.write)(fd, bytes.as_ptr(), bytes.len()) }
    }

    fn sample(&self, mut compare_thread: bool) -> (report::Times, bool) {
        // SAFETY: Lock::Report protects the native pthread identity and the
        // callback updates only this initialized, exclusive comparison flag.
        let times = unsafe { (self.sample)(now_ns() / 1000, &mut compare_thread) };
        (times, compare_thread)
    }

    fn offset(&self, address: usize) -> usize {
        (self.offset)(address)
    }

    fn tracing(&self) -> bool {
        tracing()
    }

    fn set_tracing(&self, enabled: bool) {
        set_tracing(enabled);
    }

    fn drain_trace(&self, out: &mut [u8]) -> usize {
        with_frame(|frame| {
            let bytes = frame.trace.take(out.len());
            out[..bytes.len()].copy_from_slice(bytes);
            bytes.len()
        })
    }
}

fn frame_counters(io: Option<&FrameIo>) -> Counters {
    let mut counters = core::mem::MaybeUninit::uninit();
    // SAFETY: The local slot is exclusive and take_counters always initializes
    // every field when its output is non-null.
    let counters = unsafe {
        take_counters(counters.as_mut_ptr());
        counters.assume_init()
    };
    if let Some(io) = io {
        // Keep the file session separate from the short counter/trace lock.
        // Producers remain free to record while the OS samples clocks or writes.
        Lock::Report.with(|| {
            static mut SESSION: report::Session = report::Session::new();
            let session = &raw mut SESSION;
            // SAFETY: Only this critical section accesses SESSION. No borrow
            // survives record and no callback re-enters the report consumer.
            let session = unsafe { &mut *session };
            session.record(&counters, io);
        });
    }
    counters
}

#[cfg(native_mfcs_test)]
pub fn shadow_frame() -> (u32, u32) {
    // SAFETY: compiler_abi.c publishes its immutable diagnostics table
    // for the life of the process, or null in a release build.
    unsafe extern "C" {
        static pectin_mfcs_frame_io: Option<&'static FrameIo>;
    }
    // SAFETY: The shared report lock serializes callback delivery.
    let frame = frame_counters(unsafe { pectin_mfcs_frame_io }).snapshot();
    (frame.shadow_hits, frame.shadow_misses)
}

/// # Safety
/// Supply optional exclusive storage for one mfcs_perf_frame and optionally
/// lend the immutable synchronous diagnostics table defined in compiler_abi.c.
// SAFETY: mfcs_perf_take forwards its optional result and static table.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_perf_take(out: *mut report::Snapshot, io: Option<&FrameIo>) {
    let counters = frame_counters(io);
    if !out.is_null() {
        // SAFETY: The caller supplies one complete slot, possibly uninitialized.
        unsafe { out.write(counters.snapshot()) }
    }
}
