//! The native ABI handles Mesa builders and the signal-aware mapping probe.
#![allow(
    unsafe_code,
    reason = "Process entry point, mapped GPU buffers, Mesa builders and libc calls"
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
    use pectin_graphics_v3d::compiler::now_ns;

    // pthread.h uses an opaque pointer on Darwin and unsigned long on Linux.
    #[cfg(target_vendor = "apple")]
    type Thread = *mut c_void;
    #[cfg(not(target_vendor = "apple"))]
    type Thread = usize;

    static TIMEOUT: AtomicU32 = AtomicU32::new(2000);
    static DEADLINE: AtomicU64 = AtomicU64::new(0);
    static PHASE: AtomicPtr<c_char> = AtomicPtr::new(null_mut());

    // SAFETY: stdio.h, pthread.h, unistd.h and math.h on Darwin and Linux.
    // gpu_test_abi.c checks the line buffering mode on both platforms.
    unsafe extern "C" {
        #[cfg_attr(target_vendor = "apple", link_name = "__stdoutp")]
        static stdout: *mut c_void;
        #[cfg_attr(target_vendor = "apple", link_name = "__stderrp")]
        static stderr: *mut c_void;
        fn setvbuf(file: *mut c_void, buffer: *mut c_char, mode: i32, size: usize) -> i32;
        fn fprintf(file: *mut c_void, format: *const c_char, ...) -> i32;
        fn fflush(file: *mut c_void) -> i32;
        fn _exit(status: i32) -> !;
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
    /// The process runtime lends argv and stdout until return. Any MFAP
    /// payload must come from test_air2nir using the same Mesa build.
    // SAFETY: This archive provides the standalone executable's sole main.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn main(argc: i32, argv: *const *const c_char) -> i32 {
        // SAFETY: No I/O has used stdout yet. _IOLBF requests line buffering.
        let log = unsafe {
            setvbuf(stdout, null_mut(), 1, 0);
            stdout
        };
        if argc < 1 {
            return 2;
        }
        // SAFETY: argc is positive and the runtime supplies the argv array.
        let args = unsafe { core::slice::from_raw_parts(argv, argc as usize) };
        // SAFETY: Native arguments are terminated and live for this call.
        let args_iter = args[1..].iter().map(|&s| unsafe { CStr::from_ptr(s) });
        let Some(options) = crate::cli::parse(args_iter) else {
            // SAFETY: args[0] is the program name supplied by the launcher.
            unsafe {
                fprintf(
                    stderr,
                    c"usage: %s [--offline] [--timeout-ms N] [--air FILE] [--dump DIR]\n".as_ptr(),
                    args[0],
                );
            }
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
            DEADLINE.store(now_ns().wrapping_add(delta), SeqCst);
        }
        let start = now_ns();
        let ok = submit();
        let elapsed = now_ns().wrapping_sub(start);
        if phase.is_some() {
            DEADLINE.store(0, SeqCst);
        }
        (ok, elapsed / 1000)
    }

    extern "C" fn watchdog(_: *mut c_void) -> *mut c_void {
        loop {
            usleep(10000);
            let deadline = DEADLINE.load(SeqCst);
            if deadline != 0 && now_ns() > deadline {
                // SAFETY: A nonzero deadline follows publication of a static phase.
                unsafe {
                    fprintf(
                        stdout,
                        cr#"TIMEOUT  %s: no answer from the kernel within %u ms.
         The kernel aborts a stuck job on its own (~0.5 s per CL phase) and resets
         V3D; check the UART log for "[pectin:gpu] ... timeout" and
         "reset after fault: ok". Exiting.
"#
                        .as_ptr(),
                        PHASE.load(SeqCst),
                        TIMEOUT.load(SeqCst),
                    );
                    fflush(stdout);
                    _exit(3);
                }
            }
        }
    }
}

#[cfg(not(test))]
pub(crate) use native::lrintf;
