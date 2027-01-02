//! Match the initiating thread's fixed priority. A suspended lock waiter
//! must not stall the worker or keep other producers from draining the ring.

use super::{Command, Stream, reset_counts, sleep, with_state};
use core::ffi::{CStr, c_char, c_void};
use core::sync::atomic::{AtomicU32, Ordering::*};
use std::os::unix::thread::JoinHandleExt;
use std::thread;

const POLICY_RR: i32 = 2;
static WORKER_PORT: AtomicU32 = AtomicU32::new(0);

// SAFETY: Darwin pthread.h and mach/thread_act.h. compositor_abi.c checks
// the Mach field widths, counts, flavor numbers and policy word offsets.
unsafe extern "C" {
    fn pthread_self() -> *mut c_void;
    fn pthread_mach_thread_np(thread: *mut c_void) -> u32;
    fn pthread_getname_np(thread: *mut c_void, name: *mut c_char, size: usize) -> i32;
    fn thread_info(thread: u32, flavor: u32, info: *mut i32, count: *mut u32) -> i32;
    fn thread_policy_set(thread: u32, flavor: u32, policy: *mut i32, count: u32) -> i32;
    safe fn thread_suspend(thread: u32) -> i32;
    safe fn thread_resume(thread: u32) -> i32;
}

fn current_thread() -> u32 {
    // SAFETY: The current pthread remains live for this lookup.
    unsafe { pthread_mach_thread_np(pthread_self()) }
}

pub(super) fn identify_worker() {
    let mut name = [0_u8; 64];
    // SAFETY: The new worker lends a writable buffer to pthread_getname_np.
    let status =
        unsafe { pthread_getname_np(pthread_self(), name.as_mut_ptr().cast(), name.len()) };
    assert_eq!(status, 0);
    assert_eq!(
        CStr::from_bytes_until_nul(&name).unwrap(),
        c"pectin.graphics.stream"
    );
    WORKER_PORT.store(current_thread(), Release);
}

pub(super) fn set_priority() {
    let mut timeshare = 0;
    let mut importance = 12;
    let thread = current_thread();
    // SAFETY: THREAD_EXTENDED_POLICY and THREAD_PRECEDENCE_POLICY each
    // borrow one integer on the initiating thread for a synchronous call.
    unsafe {
        assert_eq!(thread_policy_set(thread, 1, &mut timeshare, 1), 0);
        assert_eq!(thread_policy_set(thread, 3, &mut importance, 1), 0);
    }
}

fn priority(thread: u32) -> (i32, i32) {
    let mut basic = [0; 10];
    let mut rr = [0; 5];
    let mut n = basic.len() as u32;
    let mut m = rr.len() as u32;
    // SAFETY: The SDK's THREAD_BASIC_INFO and THREAD_SCHED_RR_INFO records
    // fit in these integer arrays. The second query can fail for non-RR threads.
    unsafe {
        assert_eq!(thread_info(thread, 3, basic.as_mut_ptr(), &mut n), 0);
        thread_info(thread, 11, rr.as_mut_ptr(), &mut m);
    }
    (basic[5], rr[1])
}

pub(super) fn check_scheduling(stream: Stream) {
    let mine = priority(current_thread());
    let its = priority(WORKER_PORT.load(Acquire));
    if mine.0 == POLICY_RR {
        assert_eq!(its, mine);
    }

    stream.submit(Command::Slow, true);
    sleep(5000);
    let waiter = thread::spawn(|| with_state(|| {}));
    sleep(5000);
    // SAFETY: The join handle retains the pthread until after resume.
    let port = unsafe { pthread_mach_thread_np(waiter.as_pthread_t() as *mut c_void) };
    assert_eq!(thread_suspend(port), 0);
    sleep(30_000);
    stream.number(0, 1);
    super::drain();
    assert_eq!(thread_resume(port), 0);
    waiter.join().unwrap();
    reset_counts();
}
