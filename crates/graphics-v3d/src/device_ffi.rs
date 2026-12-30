//! Native device lifetime, callback and instrumentation boundary.
#![allow(
    unsafe_code,
    reason = "mfv3d.h lends caller-owned devices and transfers C allocations through backend callbacks"
)]

use crate::abi::{BackendOps, Buffer, Device};
use crate::device::report::TimedEvent;
use crate::device::{Counters, Pass, Trace, copy_name, page_aligned, report};
use crate::job::render::Job;
#[cfg(not(test))]
use crate::shader::free_cache;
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

// SAFETY: libSystem/libc stdlib.h and pthread.h, and the constants and
// wrappers in mfv3d_device_abi.c. Only the addresses of the opaque,
// statically initialized pthread mutexes are used in Rust.
unsafe extern "C" {
    fn calloc(count: usize, size: usize) -> *mut c_void;
    fn free(ptr: *mut c_void);
    safe fn abort() -> !;
    fn pthread_mutex_lock(mutex: *mut c_void) -> c_int;
    fn pthread_mutex_unlock(mutex: *mut c_void) -> c_int;
    static mut pectin_v3d_probe_lock: c_void;
    static mut pectin_v3d_bo_lock: c_void;
    static mut pectin_v3d_perf_lock: c_void;
    static mut pectin_v3d_report_lock: c_void;
    static pectin_v3d_get_param: c_ulong;
    static pectin_v3d_info_size: usize;
    safe fn pectin_v3d_ioctl_error(unsupported: bool) -> c_int;
    fn pectin_v3d_has_draw_index(info: *const c_void) -> bool;
    static pectin_v3d_clock: c_int;
    #[cfg(target_os = "macos")]
    fn clock_gettime_nsec_np(clock: c_int) -> u64;
    #[cfg(not(target_os = "macos"))]
    fn clock_gettime(clock: c_int, ts: *mut Timespec) -> c_int;
}

// SAFETY: Mesa 26.3.2 broadcom/{common/v3d_device_info,compiler/v3d_compiler}.h,
// and compiler/glsl_types.h. Device info and compiler remain
// opaque except for the leading uint8_t ver checked against the native header.
unsafe extern "C" {
    fn v3d_get_device_info(fd: c_int, info: *mut c_void, ioctl: Ioctl) -> bool;
    fn glsl_type_singleton_init_or_ref();
    fn glsl_type_singleton_decref();
    fn v3d_compiler_init(info: *const c_void, max_inline_buffers: u32) -> *const c_void;
    fn v3d_compiler_free(compiler: *const c_void);
}

// SAFETY: The host fixtures omit the Mesa shader module. Their device_mesa.c
// stub reads the live device and checks teardown order against the C reference.
#[cfg(test)]
unsafe extern "C" {
    #[link_name = "mf_shader_cache_free"]
    fn free_cache(dev: *mut Device);
}

enum Lock {
    Probe,
    Buffers,
    Performance,
    Report,
}

impl Lock {
    fn with<R>(self, run: impl FnOnce() -> R) -> R {
        let mutex = match self {
            Self::Probe => &raw mut pectin_v3d_probe_lock,
            Self::Buffers => &raw mut pectin_v3d_bo_lock,
            Self::Performance => &raw mut pectin_v3d_perf_lock,
            Self::Report => &raw mut pectin_v3d_report_lock,
        };
        // SAFETY: These process-lifetime mutexes are initialized by C. Never
        // enter a critical section without exclusive access to its state.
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
unsafe extern "C" fn pectin_drm_ioctl(_fd: c_int, request: c_ulong, arg: *mut c_void) -> c_int {
    let dev = INITIALIZING.load(Ordering::Relaxed);
    // SAFETY: This constant is initialized by the platform's DRM_IOWR macro.
    if request != unsafe { pectin_v3d_get_param } || dev.is_null() {
        return pectin_v3d_ioctl_error(true);
    }
    // SAFETY: mf_device_init keeps the table and backend alive during the probe.
    let (ops, backend) = unsafe { (&*(*dev).ops, (*dev).backend) };
    let query = arg.cast::<GetParam>();
    let value = if let Some(builtin) = ops.builtin() {
        // SAFETY: The static table identifies the immutable backend registers.
        let Some(value) = (unsafe { (builtin.param)(backend, (*query).param) }) else {
            return pectin_v3d_ioctl_error(false);
        };
        value
    } else {
        let Some(get_param) = ops.get_param else {
            return pectin_v3d_ioctl_error(true);
        };
        let mut value = 0;
        // SAFETY: The request determines the arg layout. The native backend
        // borrows a separate writable slot and may leave it untouched on error.
        if !unsafe { get_param(backend, (*query).param, &mut value) } {
            return pectin_v3d_ioctl_error(false);
        }
        value
    };
    // SAFETY: The caller supplied the output field. Never overwrite it on error.
    unsafe { (*query).value = value };
    0
}

/// # Safety
/// Supply exclusive aligned device storage and
/// keep the immutable operations table and its backend alive until finish.
/// Callbacks must honor mfv3d.h and may not reenter device initialization.
// SAFETY: Sole implementation of mfv3d.h's device constructor.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_device_init(
    dev: *mut Device,
    ops: *const BackendOps,
    backend: *mut c_void,
) -> bool {
    // SAFETY: The caller lends the device and its backend through finish.
    unsafe { initialize(dev, ops, backend) }
}

/// # Safety
/// As for mf_device_init, lend exclusive device storage and a matching
/// immutable operations table and live backend through device teardown.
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
        (*dev).devinfo = calloc(1, pectin_v3d_info_size);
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
    // SAFETY: v3d_device_info.h declares ver as its first byte.
    if !ok || unsafe { info.cast::<u8>().read() } != 71 {
        // SAFETY: No compiler or other user has acquired the allocation.
        unsafe {
            free(info);
            (*dev).devinfo = null_mut();
        }
        return false;
    }
    // SAFETY: Mesa has populated this device. Its singleton reference and
    // info survive until finish even if compiler creation returns null.
    // Metal uses real UBOs, so request zero inline uniform buffers.
    unsafe {
        (*dev).has_draw_index_record = pectin_v3d_has_draw_index(info);
        glsl_type_singleton_init_or_ref();
        (*dev).compiler = v3d_compiler_init(info, 0);
        !(*dev).compiler.is_null()
    }
}

/// # Safety
/// Finish a device with a successful probe and matching GLSL reference
/// exactly once. The backend must remain live, GPU use and compiler calls
/// must have ended, and this thread must not be the cache's dispatch queue.
// SAFETY: Sole implementation of the mfv3d.h destructor.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_device_finish(dev: *mut Device) {
    // SAFETY: The caller returns the initialized device after its last use.
    unsafe { finish(dev) }
}

/// # Safety
/// Finish one successfully initialized device under the mf_device_finish
/// contract, after all jobs retire and before closing the backend.
pub(crate) unsafe fn finish(dev: *mut Device) {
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
        free((*dev).devinfo);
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
/// Same lifetime and callback contract as allocate_buffer.
// SAFETY: mfv3d.h hands the result to the caller until mf_bo_destroy.
#[cfg(not(feature = "hosted"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_bo_create_ex(
    dev: *mut Device,
    size: u32,
    name: *const c_char,
    need_map: bool,
) -> *mut Buffer {
    // SAFETY: Forward the caller's device, name and mapping request unchanged.
    unsafe { allocate_buffer(dev, size, name, need_map) }
}

/// # Safety
/// Same lifetime and callback contract as allocate_buffer.
// SAFETY: mfv3d.h's original allocator always requests a CPU mapping.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_bo_create(dev: *mut Device, size: u32, name: *const c_char) -> *mut Buffer {
    // SAFETY: Forward the caller's device and name unchanged.
    unsafe { allocate_buffer(dev, size, name, true) }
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

/// # Safety
/// Return a retired BO to its originating device as required by release_buffer.
// SAFETY: This is the unique mfv3d.h release operation for caller-owned BOs.
#[cfg(any(test, not(feature = "hosted"), feature = "compiler-test"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_bo_destroy(dev: *mut Device, bo: *mut Buffer) {
    // SAFETY: Transfer exclusive ownership under the caller's contract.
    unsafe { release_buffer(dev, bo) }
}

#[cfg(not(target_os = "macos"))]
#[repr(C)]
#[derive(Default)]
struct Timespec {
    sec: core::ffi::c_long,
    nsec: core::ffi::c_long,
}

// SAFETY: mfv3d.h declares this process-wide monotonic timer.
#[cfg(any(not(feature = "hosted"), feature = "compiler-test"))]
#[unsafe(no_mangle)]
extern "C" fn mf_perf_now_ns() -> u64 {
    now_ns()
}

pub fn now_ns() -> u64 {
    #[cfg(target_os = "macos")]
    // SAFETY: time.h supplies the CLOCK_UPTIME_RAW constant and libSystem
    // returns the nanosecond count directly.
    unsafe {
        clock_gettime_nsec_np(pectin_v3d_clock)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let mut ts = Timespec::default();
        // SAFETY: Linux LP64 time.h declares two longs. The native clock
        // constant is CLOCK_MONOTONIC and ts is an exclusive output.
        unsafe { clock_gettime(pectin_v3d_clock, &mut ts) };
        (ts.sec as u64)
            .wrapping_mul(1_000_000_000)
            .wrapping_add(ts.nsec as u64)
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

// Rust renderers and the native entry points share a single set of counters.
// Only the native comparisons still call the original compiler and queue hooks.
macro_rules! shared_recorder {
    ($(#[$attr:meta])* $name:ident($($arg:ident : $ty:ty),*) => $helper:ident, $record:ident) => {
        pub fn $helper($($arg: $ty),*) {
            with_frame(|frame| frame.counters.$record($($arg),*));
        }

        // SAFETY: Forward the value-only mfv3d.h arguments in declaration order.
        $(#[$attr])*
        #[unsafe(no_mangle)]
        extern "C" fn $name($($arg: $ty),*) {
            $helper($($arg),*);
        }
    };
}

shared_recorder!(#[cfg(any(test, feature = "compiler-test"))] mf_perf_record_setup(air: u64, variant: u64)
    => record_setup, setup);
shared_recorder!(#[cfg(test)] mf_perf_record_shadow_hit() => record_shadow_hit, shadow_hit);
shared_recorder!(#[cfg(test)] mf_perf_record_shadow_miss() => record_shadow_miss, shadow_miss);
shared_recorder!(#[cfg(test)] mf_perf_record_compile(compiler: u64, total: u64, cached: bool,
    disk_hit: bool, disk_attempt: bool, stored: bool) => record_compile, compile);
shared_recorder!(#[cfg(test)] mf_perf_record_kcall(kind: u32, ns: u64, gpu_us: u64) => record_kcall, kcall);
shared_recorder!(#[cfg(test)] mf_perf_record_job(target: u64, render: u64, load: c_int) => record_job, job);
shared_recorder!(#[cfg(test)] mf_perf_record_mfws(ns: u64) => record_mfws, mfws);
shared_recorder!(#[cfg(test)] mf_perf_record_job_latency(ns: u64) => record_latency, latency);
shared_recorder!(#[cfg(test)] mf_perf_record_sync(ns: u64, bytes: u64, skipped_bytes: u64, calls: u32, skipped: u32)
    => record_sync, sync);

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
    with_frame(|frame| {
        frame.counters.scanout(
            ns,
            slot,
            [fresh, full, fused, same_source, other_slot, lost, remapped],
        )
    });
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

/// # Safety
/// Supply null or lend a readable NUL-terminated name until return.
// SAFETY: Export mfv3d.h's compute timer with its optional name.
#[cfg(test)]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_perf_record_csd(ns: u64, name: *const c_char) {
    // SAFETY: A non-null input is a C string borrowed for this call.
    let name = (!name.is_null()).then(|| unsafe { CStr::from_ptr(name) });
    record_compute(ns, name);
}

pub fn record_compute(ns: u64, name: Option<&CStr>) {
    trace_timing(TimedEvent::Compute(name), ns);
    with_frame(|frame| frame.counters.csd(ns, name));
}

// SAFETY: Export mfv3d.h's shadow conversion timer to the backend fixture.
#[cfg(test)]
#[unsafe(no_mangle)]
extern "C" fn mf_perf_record_shadow_tfu(ns: u64) {
    record_shadow_tfu(ns);
}

pub fn record_shadow_tfu(ns: u64) {
    trace_timing(TimedEvent::ShadowTfu, ns);
    with_frame(|frame| frame.counters.shadow_tfu(ns));
}

/// # Safety
/// Lend null or a readable job. For pending jobs keep the first render
/// target alive, and for successful jobs supply initialized command lists.
// SAFETY: mfv3d.h passes enum mf_rp_end as a 32-bit scalar.
#[cfg(test)]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_perf_record_mfrp(ns: u64, job: *const Job, reason: u32, pending: u32) {
    // SAFETY: Forward the fixture's optional native job unchanged.
    unsafe { record_render_pass(ns, job.cast(), reason, pending) }
}

/// # Safety
/// Keep the current job alive and its draw count stable under the
/// compiler lock, including on a failed final submission.
#[cfg(not(test))]
pub unsafe fn job_draw_count(job: *const c_void) -> u32 {
    // SAFETY: The count is initialized before any draw can be recorded.
    unsafe { (*job.cast::<Job>()).draw_count }
}

/// # Safety
/// Supply a live locked job after all coverage updates have completed.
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

#[cfg(test)]
// SAFETY: The device comparison supplies an opaque uintptr_t key.
#[unsafe(no_mangle)]
extern "C" fn mf_perf_record_flush(caller: usize, ns: u64, had_work: bool) {
    record_flush(caller, ns, had_work);
}

pub fn record_flush(caller: usize, ns: u64, had_work: bool) {
    with_frame(|frame| frame.counters.flush(ns));
    if had_work {
        trace_timing(TimedEvent::Flush, ns);
        with_frame(|frame| frame.counters.flush_work(caller, ns));
    }
}

// SAFETY: mfv3d.h's tracing getter and setter share a relaxed atomic flag.
#[unsafe(no_mangle)]
extern "C" fn mf_perf_tracing() -> bool {
    tracing()
}

pub fn tracing() -> bool {
    TRACING.load(Ordering::Relaxed)
}

// SAFETY: The argument is a C bool, with no other state published by this call.
#[cfg(not(feature = "hosted"))]
#[unsafe(no_mangle)]
extern "C" fn mf_perf_set_tracing(on: bool) {
    set_tracing(on);
}

fn set_tracing(on: bool) {
    TRACING.store(on, Ordering::Relaxed);
}

/// # Safety
/// Lend the initialized prefix of the C formatter's local event buffer.
// SAFETY: Private callback from mf_perf_trace in mfv3d_device_abi.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_v3d_trace_append(event: *const u8, length: usize) {
    // SAFETY: vsnprintf initialized these bytes, including any embedded NUL.
    let event = unsafe { core::slice::from_raw_parts(event, length) };
    append_trace(event);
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
// SAFETY: Native mfv3d.h trace drain returns the copied byte count.
#[cfg(not(feature = "hosted"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_perf_trace_take(out: *mut u8, cap: usize) -> usize {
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
/// Supply null to discard or one aligned writable mf_perf_counters record.
// SAFETY: mfv3d.h permits uninitialized output and transfers no ownership.
#[cfg(not(feature = "hosted"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_perf_take_reset(out: *mut Counters) {
    // SAFETY: Forward the native caller's optional output unchanged.
    unsafe { take_counters(out) }
}

/// # Safety
/// Supply null or a disjoint writable record. Preserve padding in native
/// snapshots because device_parity compares the full counter representation.
unsafe fn take_counters(out: *mut Counters) {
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

/// # Safety
/// Supply optional exclusive storage for one mfcs_perf_frame and optionally
/// lend the immutable synchronous diagnostics table defined in mfcs.c.
// SAFETY: mfcs_perf_take forwards its optional result and static table.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_perf_take(out: *mut report::Snapshot, io: Option<&FrameIo>) {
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
    if !out.is_null() {
        // SAFETY: The caller supplies one complete slot, possibly uninitialized.
        unsafe { out.write(counters.snapshot()) }
    }
}
