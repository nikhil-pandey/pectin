//! The Linux stream workload uses POSIX synchronization and a monotonic
//! clock. The startup mutex never protects a live stream operation.

use super::{pthread_mutex_lock, pthread_mutex_unlock};
use core::ffi::c_void;
use core::ptr::null_mut;
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

const CLOCK_MONOTONIC: i32 = 1;
const EINTR: i32 = 4;

// SAFETY: stream_abi.c checks Linux timespec and constants and provides
// process-lifetime pthread_mutex_t and sem_t storage. Only libc accesses
// the opaque objects. The functions match time.h, semaphore.h and errno.h.
unsafe extern "C" {
    static mut pectin_stream_once_lock: c_void;
    static mut pectin_stream_wake: c_void;
    fn clock_gettime(clock: i32, time: *mut [i64; 2]) -> i32;
    fn sem_init(sem: *mut c_void, shared: i32, value: u32) -> i32;
    pub(super) fn sem_post(sem: *mut c_void) -> i32;
    fn sem_wait(sem: *mut c_void) -> i32;
    fn __errno_location() -> *mut i32;
    safe fn abort() -> !;
}

pub(super) fn now_ns() -> u64 {
    let mut time = [0; 2];
    // SAFETY: The checked timespec consists of two signed 64-bit words.
    unsafe { clock_gettime(CLOCK_MONOTONIC, &mut time) };
    (time[0] as u64)
        .wrapping_mul(1_000_000_000)
        .wrapping_add(time[1] as u64)
}

pub(super) fn once(start: impl FnOnce()) {
    static ATTEMPTED: AtomicBool = AtomicBool::new(false);
    let lock = &raw mut pectin_stream_once_lock;
    // SAFETY: This mutex is initialized before the first start. It guards
    // the entire attempt, including failure, and orders every later caller.
    unsafe { pthread_mutex_lock(lock) };
    if !ATTEMPTED.load(Relaxed) {
        start();
        ATTEMPTED.store(true, Relaxed);
    }
    // SAFETY: This same thread acquired the startup mutex above.
    unsafe { pthread_mutex_unlock(lock) };
}

/// # Safety
/// Call once under the startup mutex before publishing the semaphore.
pub(super) unsafe fn create_semaphore() -> *mut c_void {
    let sem = &raw mut pectin_stream_wake;
    // SAFETY: This thread has exclusive use of the uninitialized sem_t.
    if unsafe { sem_init(sem, 0, 0) } == 0 {
        sem
    } else {
        null_mut()
    }
}

/// # Safety
/// Only the worker waits, using the semaphore returned by create_semaphore.
pub(super) unsafe fn sleep(sem: *mut c_void) {
    // SAFETY: The semaphore remains live throughout every wait. Inspect
    // this thread's errno immediately on failure, before any other call.
    unsafe {
        while sem_wait(sem) != 0 {
            if *__errno_location() != EINTR {
                abort();
            }
        }
    }
}
