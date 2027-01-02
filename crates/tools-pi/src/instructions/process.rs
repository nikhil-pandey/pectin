//! The parent stays single-threaded. The child inherits the private mapping
//! and finishes with _exit, including when an instruction fails its check.
#![allow(
    unsafe_code,
    reason = "Darwin process, signal, clock and stdio interfaces"
)]

use std::ffi::{CStr, c_char, c_void};
use std::os::unix::process::ExitStatusExt;
use std::process::ExitStatus;

pub(super) const SIGBUS: i32 = 10;
const CLOCK_UPTIME_RAW: i32 = 8;

// SAFETY: Darwin unistd.h and sys/wait.h use 32-bit pid_t and wait status.
// stdio.h maps stdout to __stdoutp. time.h returns unsigned nanoseconds.
unsafe extern "C" {
    static mut __stdoutp: *mut c_void;
    fn fflush(stream: *mut c_void) -> i32;
    fn printf(format: *const c_char, ...) -> i32;
    fn puts(message: *const c_char) -> i32;
    fn strsignal(signal: i32) -> *const c_char;
    fn fork() -> i32;
    fn waitpid(child: i32, status: &mut i32, options: i32) -> i32;
    fn _exit(status: i32) -> !;
    safe fn clock_gettime_nsec_np(clock: i32) -> u64;
}

pub(super) fn now() -> f64 {
    clock_gettime_nsec_np(CLOCK_UPTIME_RAW) as f64
}

pub(super) fn atomic_time(ns: f64, offset: u32) {
    // SAFETY: The format takes one double and one unsigned int.
    unsafe {
        printf(
            c"      %.0f ns for an atomic addition at offset %u\n".as_ptr(),
            ns,
            offset,
        )
    };
}

pub(super) fn blas_time(ns: f64) {
    // SAFETY: The format takes one double.
    unsafe {
        printf(
            c"      %.1f ns for each number in cblas_zscal\n".as_ptr(),
            ns,
        )
    };
}

pub(super) fn flush() {
    // SAFETY: The probe never replaces or closes the libc stream.
    unsafe { fflush(__stdoutp) };
}

pub(super) fn check(name: &CStr, test: impl FnOnce() -> i32, expected_signal: i32) -> bool {
    flush();
    // SAFETY: Only the single-threaded parent forks. Worker threads and
    // Accelerate calls run exclusively in children. No stdout lock is held.
    let child = unsafe { fork() };
    if child == 0 {
        let code = test();
        // SAFETY: Finish the child without running inherited exit handlers.
        unsafe { _exit(code) };
    }
    let mut status = 0;
    // SAFETY: Wait only for this child and pass an exclusive status word.
    let waited = child > 0 && unsafe { waitpid(child, &mut status, 0) } == child;
    let result = ExitStatus::from_raw(status);
    let signal = result.signal().unwrap_or(0);
    let passed = waited && signal == expected_signal && (signal != 0 || result.code() == Some(0));
    let verdict = if passed { c"PASS" } else { c"FAIL" };
    // SAFETY: All strings are terminated and live for the calls. Only the
    // parent queries Darwin's signal name, using a signal from waitpid.
    unsafe {
        printf(c"%s  %s".as_ptr(), verdict.as_ptr(), name.as_ptr());
        if signal != 0 {
            printf(c" (%s)".as_ptr(), strsignal(signal));
        }
        puts(c"".as_ptr());
    }
    passed
}

// Keep libc's signal dispositions for the deliberate SIGBUS checks.
// SAFETY: Sole entry point of this executable. The parent uses libc stdout
// and forks before creating any workers or invoking Accelerate.
#[unsafe(no_mangle)]
pub extern "C" fn main() -> i32 {
    let passed = super::run();
    let verdict = if passed {
        c"All checks passed"
    } else {
        c"Some checks failed"
    };
    // SAFETY: The final message is a static terminated C string.
    unsafe { puts(verdict.as_ptr()) };
    i32::from(!passed)
}
