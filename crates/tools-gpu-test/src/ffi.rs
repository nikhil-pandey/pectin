//! The native driver owns the Mesa records and the signal-aware mapping probe.
#![allow(
    unsafe_code,
    reason = "Native diagnostic entry, borrowed argv and libc calls"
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
mod native {
    use super::*;
    use core::ptr::null;
    use core::sync::atomic::{AtomicPtr, AtomicU32, AtomicU64, Ordering::SeqCst};

    static TIMEOUT: AtomicU32 = AtomicU32::new(2000);
    static DEADLINE: AtomicU64 = AtomicU64::new(0);
    static PHASE: AtomicPtr<c_char> = AtomicPtr::new(null_mut());

    // SAFETY: These definitions in gpu_test.c implement platform-specific
    // standard streams, Mach time, pthread startup and the native workload.
    unsafe extern "C" {
        fn pectin_gpu_run(offline: bool, air: *const c_char, dump: *const c_char) -> i32;
        fn pectin_gpu_usage(name: *const c_char);
        safe fn pectin_gpu_now_ns() -> u64;
        fn pectin_gpu_timeout(phase: *const c_char, ms: u32) -> !;
        safe fn usleep(micros: u32) -> i32;
        safe fn lrintf(value: f32) -> core::ffi::c_long;
    }

    /// # Safety
    /// argv contains argc readable, non-null C strings including the program name.
    /// The native launcher calls this once and keeps argv live until return.
    // SAFETY: Sole entry point called by the native tool's main.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn pectin_gpu_main(argc: i32, argv: *const *const c_char) -> i32 {
        if argc < 1 {
            return 2;
        }
        // SAFETY: argc is positive and the launcher supplies the argv array.
        let args = unsafe { core::slice::from_raw_parts(argv, argc as usize) };
        // SAFETY: Native arguments are terminated and live for this call.
        let args_iter = args[1..].iter().map(|&s| unsafe { CStr::from_ptr(s) });
        let Some(options) = crate::cli::parse(args_iter) else {
            // SAFETY: args[0] is the program name supplied by the launcher.
            unsafe {
                pectin_gpu_usage(args[0]);
            }
            return 2;
        };
        TIMEOUT.store(options.timeout_ms, SeqCst);
        // SAFETY: The synchronous workload borrows argv or the static default.
        unsafe {
            pectin_gpu_run(
                options.offline,
                options.air.as_ptr(),
                options.dump.map_or(null(), CStr::as_ptr),
            )
        }
    }

    /// # Safety
    /// phase is a NUL-terminated name with static storage for the watchdog.
    // SAFETY: The native workload passes string literals, including variant names.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn pectin_gpu_arm(phase: *const c_char) {
        PHASE.store(phase.cast_mut(), SeqCst);
        let delta = u64::from(TIMEOUT.load(SeqCst)) * 1_000_000;
        DEADLINE.store(pectin_gpu_now_ns().wrapping_add(delta), SeqCst);
    }

    // SAFETY: Native submission calls this after each timed operation.
    #[unsafe(no_mangle)]
    extern "C" fn pectin_gpu_disarm() {
        DEADLINE.store(0, SeqCst);
    }

    // SAFETY: pthread entry point, ignores its context and runs until process exit.
    #[unsafe(no_mangle)]
    extern "C" fn pectin_gpu_watchdog(_: *mut core::ffi::c_void) -> *mut core::ffi::c_void {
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

    // SAFETY: The following symbols implement the diagnostic's scalar BGRA helpers.
    #[unsafe(no_mangle)]
    extern "C" fn pectin_gpu_texel(x: u32, y: u32) -> u32 {
        crate::texel(x, y)
    }

    // SAFETY: Plain packed pixel arguments, no memory accesses.
    #[unsafe(no_mangle)]
    extern "C" fn pectin_gpu_channel_difference(a: u32, b: u32) -> u32 {
        crate::channel_difference(a, b)
    }

    /// # Safety
    /// Supply four initialized normalized color components in RGBA order.
    // SAFETY: Retain the native floating-point rounding mode used by lrintf.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn pectin_gpu_clear_word(color: *const [f32; 4]) -> u32 {
        // SAFETY: The workload provides the initialized four-element array.
        let [r, g, b, a] = unsafe { *color }.map(|v| lrintf(v * 255.0) as u32);
        (a << 24) | (r << 16) | (g << 8) | b
    }
}
