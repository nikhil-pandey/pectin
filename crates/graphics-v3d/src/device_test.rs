//! The V3D device workload from tests/graphics/device_parity.c. Mesa probes
//! the simulated hardware, including the optional GET_PARAM requests.
use super::{Offline, allocate_request, initialize, mf_offline_ops, read_parameter};
use crate::abi::{Buffer, Device};
use crate::device_ffi::{self as device, compiler::state};
use core::cell::Cell;
use core::ffi::{CStr, c_char, c_int, c_void};
use core::mem::MaybeUninit;
use core::ptr::{self, null, null_mut};
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::boxed::Box;
use std::{thread, thread_local};

#[path = "device_test/counters.rs"]
mod counters;
#[path = "device_test/layout.rs"]
mod layout;
#[path = "device_test/render.rs"]
mod render;

// SAFETY: The two hosts expose a writable errno slot for the calling thread.
// job_packets.h checks ENOTTY and the independent native clock IDs.
unsafe extern "C" {
    #[cfg_attr(target_os = "macos", link_name = "__error")]
    #[cfg_attr(not(target_os = "macos"), link_name = "__errno_location")]
    fn errno_slot() -> *mut c_int;
    #[cfg(target_os = "macos")]
    fn clock_gettime_nsec_np(clock: c_int) -> u64;
    #[cfg(not(target_os = "macos"))]
    fn clock_gettime(clock: c_int, result: *mut ReferenceTime) -> c_int;
}

#[cfg(not(target_os = "macos"))]
#[repr(C)]
#[derive(Default)]
struct ReferenceTime {
    seconds: i64,
    nanos: i64,
}

fn reference_clock() -> u64 {
    #[cfg(target_os = "macos")]
    // SAFETY: Darwin's CLOCK_UPTIME_RAW returns a nanosecond count.
    unsafe {
        clock_gettime_nsec_np(8)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let mut time = ReferenceTime::default();
        // SAFETY: The caller lends one LP64 timespec for CLOCK_MONOTONIC.
        assert_eq!(unsafe { clock_gettime(1, &mut time) }, 0);
        time.seconds as u64 * 1_000_000_000 + time.nanos as u64
    }
}

// Copied tables use the two allocation forms through their Rust callbacks.
// Keep the legacy allocator's fixed mapping request even for an unmapped BO.
pub(super) unsafe fn bo_alloc(
    backend: *mut c_void,
    size: u32,
    name: *const c_char,
    out: *mut Buffer,
) -> bool {
    // SAFETY: The device lock serializes the backend and the new slot is exclusive.
    unsafe { allocate_request(backend, size, name, None, out) }
}

pub(super) unsafe fn bo_alloc_ex(
    backend: *mut c_void,
    size: u32,
    name: *const c_char,
    mapped: bool,
    out: *mut Buffer,
) -> bool {
    // SAFETY: The device lock serializes the backend and the new slot is exclusive.
    unsafe { allocate_request(backend, size, name, Some(mapped), out) }
}

thread_local! {
    static PROBE: Cell<*mut c_void> = const { Cell::new(null_mut()) };
    static QUERIES: Cell<u32> = const { Cell::new(0) };
}

unsafe fn check_backend(ctx: *mut c_void, param: u32, value: *mut u64) -> bool {
    assert_eq!(ctx, PROBE.get());
    QUERIES.set(QUERIES.get() + 1);
    thread::yield_now();
    // SAFETY: Each thread retains its own backend and the Mesa callback lends
    // one disjoint output. The probe must never see another thread's context.
    unsafe { read_parameter(ctx, param, value) }
}

fn gpu() -> Box<Offline> {
    let mut storage = Box::<Offline>::new_uninit();
    // SAFETY: Initialize every field of the two-megabyte allocation in place.
    unsafe {
        initialize(storage.as_mut_ptr());
        storage.assume_init()
    }
}

impl Offline {
    pub(crate) fn allocation_state(&self) -> (u32, u32, u32) {
        let buffers = &self.buffers;
        (buffers.bo_count, buffers.last_handle, buffers.next_va)
    }

    pub(crate) fn compute_log(&self) -> &[MaybeUninit<crate::abi::SubmitCsd>] {
        &self.csd[..self.csd_count as usize]
    }

    pub(crate) fn take_sync_bytes(&self) -> [u64; 2] {
        let frame = counters::snapshot();
        [
            u64::from_ne_bytes(frame[296..304].try_into().unwrap()),
            u64::from_ne_bytes(frame[304..312].try_into().unwrap()),
        ]
    }
}

fn probe_worker(ready: &AtomicU32) {
    let mut ops = mf_offline_ops;
    ops.get_param = Some(check_backend);
    let mut gpu = gpu();
    gpu.identity.core_ident0 = 4 << 24;
    gpu.identity.core_ident1 = 2;
    let backend = ptr::from_mut(&mut *gpu).cast();
    PROBE.set(backend);
    ready.fetch_add(1, SeqCst);
    while ready.load(SeqCst) < 4 {
        thread::yield_now();
    }
    for _ in 0..256 {
        let mut dev = MaybeUninit::<Device>::uninit();
        QUERIES.set(0);
        // SAFETY: The local table and backend live through every synchronous
        // probe. Mesa recognizes 4.2 but the device rejects it before GLSL.
        unsafe {
            assert!(!device::initialize(dev.as_mut_ptr(), &ops, backend));
            assert!((*dev.as_ptr()).devinfo.is_null());
        }
        assert!(QUERIES.get() >= 2);
    }
    PROBE.set(null_mut());
}

fn device_lifetime(gpu: &mut Offline) {
    let mut storage = MaybeUninit::<Device>::uninit();
    let dev = storage.as_mut_ptr();
    let mut ops = mf_offline_ops;
    let gpu = ptr::from_mut(gpu);
    let backend = gpu.cast();
    state(|compiler| *compiler = Default::default());
    ops.get_param = None;
    // SAFETY: Each probe initializes the entire slot. The two rejected probes
    // release their device records. Only the current thread touches errno.
    unsafe {
        *errno_slot() = 0;
        assert!(!device::initialize(dev, &ops, backend));
        assert!((*dev).devinfo.is_null());
        assert_eq!(*errno_slot(), 25);
        ops = mf_offline_ops;
        (*gpu).identity.core_ident0 = 4 << 24;
        (*gpu).identity.core_ident1 = 2;
        assert!(!device::initialize(dev, &ops, backend));
        assert!((*dev).devinfo.is_null());
        state(|s| assert_eq!(s.refs, 0));
        initialize(gpu);
    }

    state(|s| s.reject = true);
    // SAFETY: Compiler rejection keeps the Mesa record and singleton alive.
    // Finish releases both before the device slot is reused.
    unsafe {
        assert!(!device::initialize(dev, &ops, backend));
        assert!(!(*dev).devinfo.is_null() && (*dev).compiler.is_null());
        state(|s| assert_eq!((s.refs, s.inits), (1, 1)));
        device::finish(dev);
    }
    state(|s| assert_eq!((s.refs, s.frees, s.cache_frees), (0, 0, 1)));

    for rev in 7..=10 {
        state(|compiler| *compiler = Default::default());
        // SAFETY: The stable backend and each immutable callback table live
        // through finish. No other thread touches this device or its buffers.
        unsafe {
            (*gpu).identity.hub_ident3 = rev << 8;
            assert!(device::initialize(dev, &ops, backend));
            assert!(ptr::eq((*dev).ops, &ops));
            assert_eq!((*dev).backend, backend);
            let info = (*dev).devinfo;
            state(|s| assert_eq!(info.cast_const(), s.info));
            assert_eq!((*info).revision, rev as u8);
            // The successful Mesa probe populated the VPM field. Other
            // clients can still leave this part of their record opaque.
            assert_eq!(
                ((*info).qpu_count, (*info).vpm_size.assume_init()),
                (16, 16_384)
            );
            assert_eq!((*dev).has_draw_index_record, rev >= 10);
            assert!(!(*dev).compiler.is_null());

            let name = c"a buffer with an intentionally long name";
            let bo = device::allocate_buffer(dev, 4097, name.as_ptr(), true);
            assert!(!bo.is_null() && !(*bo).map.is_null());
            assert_eq!((*bo).size, 8192);
            assert_eq!(
                CStr::from_bytes_until_nul(&(*bo).name)
                    .unwrap()
                    .count_bytes(),
                31
            );
            device::release_buffer(dev, bo);
            device::release_buffer(dev, null_mut());

            let bo = device::allocate_buffer(dev, u32::MAX, null(), false);
            assert!(!bo.is_null() && (*bo).size == 0 && (*bo).map.is_null() && (*bo).no_sync);
            device::release_buffer(dev, bo);
            (*gpu).buffers.bo_count = 1024;
            assert!(device::allocate_buffer(dev, 1, null(), true).is_null());
            (*gpu).buffers.bo_count = 0;
            let shared = device::allocate_buffer(dev, 1, null(), false);
            assert!(!shared.is_null() && (*shared).map.is_null());
            (*dev).csd_shared_bo = shared;

            let mut legacy = ops;
            legacy.bo_alloc_ex = None;
            (*dev).ops = &legacy;
            let uniform = device::allocate_buffer(dev, 4096, c"legacy".as_ptr(), false);
            assert!(!uniform.is_null() && !(*uniform).map.is_null());
            (*dev).csd_unif_bo = uniform;
            device::finish(dev);
            // finish clears the device in place, including the seven padding bytes.
            assert_eq!(*dev.cast::<[u8; 64]>(), [0; 64]);
            assert_eq!((*gpu).buffers.bo_count, 0);
        }
        state(|s| assert_eq!((s.refs, s.frees, s.cache_frees), (0, 1, 1)));
    }
}

#[test]
fn probes_buffers_counters_and_trace() {
    let ready = AtomicU32::new(0);
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| probe_worker(&ready));
        }
    });

    let mut gpu = gpu();
    device_lifetime(&mut gpu);
    // SAFETY: With all probe threads joined and no active device, the
    // GET_PARAM request rejects the null argument without reading it.
    unsafe {
        assert_eq!(
            device::device_ioctl(-1, device::pectin_v3d_get_param, null_mut()),
            -1
        );
        assert_eq!(*errno_slot(), 25);
    }
    let before = reference_clock();
    let now = device::now_ns();
    assert!(before <= now && now <= reference_clock());
    counters::run(&mut gpu);
    // Run dispatches and transfers in sequence with the frame workload.
    // They drain the same process-wide counters after each measurement.
    crate::compute_ffi::tests::run(&mut self::gpu());
    render::run(&mut self::gpu());
    crate::job_ffi::render::tests::run(&gpu);
    layout::run(&gpu);
}
