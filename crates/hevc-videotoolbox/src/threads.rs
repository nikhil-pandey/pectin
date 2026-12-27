//! Native synchronization storage for the engine and software decoder.
use core::ffi::c_void;

// On Darwin, <sys/_pthread/_pthread_types.h> includes a long before the opaque
// bytes. tests/hevc/software_layout.c checks storage and alignment on both OSes.
pub(crate) type Mutex = [u64; 8];
pub(crate) type Condition = [u64; 6];

// SAFETY: These are the pthread.h signatures. Initialize in the final location,
// keep alive through the last waiter, and destroy only after all users stop.
#[allow(
    unsafe_code,
    reason = "opaque libSystem and glibc synchronization objects"
)]
unsafe extern "C" {
    pub(crate) fn pthread_mutex_init(lock: *mut Mutex, attr: *const c_void) -> i32;
    pub(crate) fn pthread_mutex_destroy(lock: *mut Mutex) -> i32;
    pub(crate) fn pthread_mutex_lock(lock: *mut Mutex) -> i32;
    pub(crate) fn pthread_mutex_unlock(lock: *mut Mutex) -> i32;
    pub(crate) fn pthread_cond_init(change: *mut Condition, attr: *const c_void) -> i32;
    pub(crate) fn pthread_cond_destroy(change: *mut Condition) -> i32;
    pub(crate) fn pthread_cond_broadcast(change: *mut Condition) -> i32;
}
