//! Exercise the actual detached utility thread and Darwin QoS override.
//! A successful priority wait must raise and then restore the runner.

use super::{Configuration, Ptr, usleep};
use crate::pipeline_test::{
    pectin_fixture_translation, pthread_cond_wait, pthread_mutex_lock, pthread_mutex_unlock,
};
use crate::render_ffi::variants::fixture::now_us;
use crate::schedule::Translation;
use core::ffi::c_int;
use core::mem::MaybeUninit;
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicI32, Ordering};

// SAFETY: The adapter checks mach/thread_info.h's count, current-priority
// offset and flavor. The pthread callback is entered by the native thread.
unsafe extern "C" {
    fn pectin_fixture_start(worker: unsafe extern "C" fn(Ptr) -> Ptr, data: Ptr) -> bool;
    fn pthread_self() -> Ptr;
    fn pthread_mach_thread_np(thread: Ptr) -> u32;
    fn thread_info(thread: u32, flavor: c_int, info: *mut c_int, count: &mut u32) -> c_int;
}

fn priority() -> i32 {
    let mut info = MaybeUninit::<[u64; 14]>::uninit();
    let mut count = 28;
    // SAFETY: pthread_self supplies the live thread. Mach receives the
    // complete aligned THREAD_EXTENDED_INFO buffer. Read pth_curpri only
    // after success, leaving the rest of the structure opaque.
    unsafe {
        let thread = pthread_mach_thread_np(pthread_self());
        let words = info.as_mut_ptr().cast::<c_int>();
        if thread_info(thread, 5, words, &mut count) != 0 {
            return -1;
        }
        words.add(9).read()
    }
}

struct Slow {
    pipeline: Ptr,
    before: AtomicI32,
    raised: AtomicI32,
    after: AtomicI32,
    done: AtomicBool,
}

/// # Safety
/// The waiting thread retains Slow and its pipeline until acquiring done.
unsafe extern "C" fn translate(data: Ptr) -> Ptr {
    // SAFETY: The caller lends the stationary record through the release
    // store below. Only this worker writes its observations.
    let slow = unsafe { &*data.cast::<Slow>() };
    // SAFETY: The main thread holds its reference through the final poll.
    let pipeline = unsafe { Configuration::retained(slow.pipeline) };
    let before = priority();
    slow.before.store(before, Ordering::Relaxed);
    // SAFETY: Claim this retained pipeline on the actual compile thread.
    unsafe { pipeline.publish(Translation::Running) };
    let end = now_us() + 5_000_000;
    let raised = loop {
        let current = priority();
        if current > before || now_us() >= end {
            break current;
        }
    };
    slow.raised.store(raised, Ordering::Relaxed);
    // SAFETY: The worker publishes completion and releases the pipeline
    // mutex before allowing the waiting draw to finish its override.
    unsafe { pipeline.publish(Translation::Done) };
    usleep(200_000);
    slow.after.store(priority(), Ordering::Relaxed);
    slow.done.store(true, Ordering::Release);
    ptr::null_mut()
}

/// # Safety
/// Retain the already translated pipeline through the detached worker's
/// last observation. No other requester may race this priority workload.
pub(super) unsafe fn check(pipeline: Ptr, owner: &Configuration, error: &mut [u8]) -> bool {
    let slow = Slow {
        pipeline,
        before: AtomicI32::new(0),
        raised: AtomicI32::new(0),
        after: AtomicI32::new(0),
        done: AtomicBool::new(false),
    };
    // SAFETY: The record is stationary through the acquire below. The
    // worker changes only atomic fields and protected native state.
    if !unsafe { pectin_fixture_start(translate, ptr::from_ref(&slow).cast_mut().cast()) } {
        return false;
    }
    let (mut lock, mut cond) = (ptr::null_mut(), ptr::null_mut());
    let (mut state, mut message) = (ptr::null(), ptr::null());
    // SAFETY: Wait on the pipeline's condition under its own mutex. Each
    // wakeup reacquires it before observing the translation state again.
    unsafe {
        pectin_fixture_translation(pipeline, &mut lock, &mut cond, &mut state, &mut message);
        pthread_mutex_lock(lock);
        while state.read() != Translation::Running as c_int {
            pthread_cond_wait(cond, lock);
        }
        pthread_mutex_unlock(lock);
    }
    let translated = owner.ensure(error);
    while !slow.done.load(Ordering::Acquire) {
        usleep(1_000);
    }
    let before = slow.before.load(Ordering::Relaxed);
    let raised = slow.raised.load(Ordering::Relaxed);
    let after = slow.after.load(Ordering::Relaxed);
    if !translated || raised <= before || after >= raised {
        eprintln!("priority {before}, {raised} while a draw waited, {after} afterwards");
        return false;
    }
    true
}
