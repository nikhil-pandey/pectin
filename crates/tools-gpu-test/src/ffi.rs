//! The native ABI handles Mesa builders and the signal-aware mapping probe.
#![allow(
    unsafe_code,
    reason = "Native launcher, mapped GPU buffers, Mesa builders and libc calls"
)]
use core::ffi::{CStr, c_char, c_ulong};
use core::ptr::null_mut;

// SAFETY: stdlib.h. Both production platforms use LP64.
unsafe extern "C" {
    fn strtoul(value: *const c_char, end: *mut *mut c_char, base: i32) -> c_ulong;
}

pub(super) fn timeout(value: &CStr) -> u32 {
    // SAFETY: Borrow the terminated input without retaining an end pointer.
    unsafe { strtoul(value.as_ptr(), null_mut(), 0) as u32 }
}

#[cfg(not(test))]
mod device;
#[cfg(not(test))]
mod nir;
#[cfg(not(test))]
pub(crate) use device::*;
#[cfg(not(test))]
pub(crate) use nir::{GROUP_SIZE, Kernel, Shader};

#[cfg(not(test))]
mod native {
    use super::*;
    use core::ffi::c_void;
    use core::ptr::null;
    use core::sync::atomic::{AtomicPtr, AtomicU32, AtomicU64, Ordering::SeqCst};

    // pthread.h uses an opaque pointer on Darwin and unsigned long on Linux.
    #[cfg(target_vendor = "apple")]
    type Thread = *mut c_void;
    #[cfg(not(target_vendor = "apple"))]
    type Thread = usize;

    static TIMEOUT: AtomicU32 = AtomicU32::new(2000);
    static DEADLINE: AtomicU64 = AtomicU64::new(0);
    static PHASE: AtomicPtr<c_char> = AtomicPtr::new(null_mut());

    // SAFETY: gpu_test_abi.c supplies the launcher's reporting and clock.
    // pthread.h, unistd.h and math.h provide the other signatures on LP64.
    unsafe extern "C" {
        fn pectin_gpu_usage(name: *const c_char);
        safe fn pectin_gpu_now_ns() -> u64;
        fn pectin_gpu_timeout(phase: *const c_char, ms: u32) -> !;
        fn pthread_create(
            thread: *mut Thread,
            attributes: *const c_void,
            entry: extern "C" fn(*mut c_void) -> *mut c_void,
            context: *mut c_void,
        ) -> i32;
        safe fn usleep(micros: u32) -> i32;
        pub(crate) safe fn lrintf(value: f32) -> core::ffi::c_long;
    }

    /// # Safety
    /// argv contains argc readable, non-null C strings including the program name.
    /// The native launcher calls this once and lends argv and stdout until return.
    /// Any MFAP payload must come from test_air2nir using the same Mesa build.
    // SAFETY: Sole entry point called by the native tool's main.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn pectin_gpu_main(
        argc: i32,
        argv: *const *const c_char,
        log: *mut c_void,
    ) -> i32 {
        if argc < 1 {
            return 2;
        }
        // SAFETY: argc is positive and the launcher supplies the argv array.
        let args = unsafe { core::slice::from_raw_parts(argv, argc as usize) };
        // SAFETY: Native arguments are terminated and live for this call.
        let args_iter = args[1..].iter().map(|&s| unsafe { CStr::from_ptr(s) });
        let Some(options) = crate::cli::parse(args_iter) else {
            // SAFETY: args[0] is the program name supplied by the launcher.
            unsafe { pectin_gpu_usage(args[0]) };
            return 2;
        };
        TIMEOUT.store(options.timeout_ms, SeqCst);
        crate::workload::start(&options);
        let mut thread = Thread::default();
        // SAFETY: pthread_create writes the thread identifier before returning.
        // The watchdog uses only process-lifetime state with default attributes.
        unsafe { pthread_create(&mut thread, null(), watchdog, null_mut()) };
        // SAFETY: Called once with stdout and the trusted optional shader file.
        let Some(gpu) = (unsafe { Device::open(&options, log) }) else {
            return 2;
        };
        let Ok(failures) = crate::workload::run(&gpu) else {
            return 2;
        };
        gpu.finish();
        crate::workload::finish(options.offline, failures)
    }

    pub(super) fn timed(
        phase: Option<&'static CStr>,
        submit: impl FnOnce() -> bool,
    ) -> (bool, u64) {
        if let Some(name) = phase {
            PHASE.store(name.as_ptr().cast_mut(), SeqCst);
            let delta = u64::from(TIMEOUT.load(SeqCst)) * 1_000_000;
            DEADLINE.store(pectin_gpu_now_ns().wrapping_add(delta), SeqCst);
        }
        let start = pectin_gpu_now_ns();
        let ok = submit();
        let elapsed = pectin_gpu_now_ns().wrapping_sub(start);
        if phase.is_some() {
            DEADLINE.store(0, SeqCst);
        }
        (ok, elapsed / 1000)
    }

    extern "C" fn watchdog(_: *mut c_void) -> *mut c_void {
        loop {
            usleep(10000);
            let deadline = DEADLINE.load(SeqCst);
            if deadline != 0 && pectin_gpu_now_ns() > deadline {
                // SAFETY: A nonzero deadline follows publication of a static phase.
                unsafe {
                    pectin_gpu_timeout(PHASE.load(SeqCst), TIMEOUT.load(SeqCst));
                }
            }
        }
    }
}

#[cfg(not(test))]
pub(crate) use native::lrintf;
