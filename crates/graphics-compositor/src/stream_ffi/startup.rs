//! Synchronous libdispatch initialization and detached pthread ownership.
//! The stream worker and Metal tint thread inherit the caller's fixed
//! priority because WindowServer may wait for either of them.

// Only Darwin supplies Mach scheduling information. Linux stream workers
// have always kept the policy inherited from pthread_create.
#[cfg(target_vendor = "apple")]
mod priority;

use super::Thread;
use core::ffi::{c_char, c_void};
use core::mem::MaybeUninit;
use core::ptr::NonNull;
use core::sync::atomic::{AtomicBool, Ordering::*};

type Attributes = [u64; 8];
const STACK_SIZE: usize = 8 << 20; // Shaders compile on these threads.

#[cfg(target_vendor = "apple")]
type ThreadId = *mut c_void;
#[cfg(not(target_vendor = "apple"))]
type ThreadId = usize;
#[cfg(target_vendor = "apple")]
const DETACHED: i32 = 2;
#[cfg(not(target_vendor = "apple"))]
const DETACHED: i32 = 1;

#[cfg(target_vendor = "apple")]
static ONCE: core::sync::atomic::AtomicIsize = core::sync::atomic::AtomicIsize::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);
#[cfg(target_vendor = "apple")]
static WORKER: core::sync::atomic::AtomicPtr<c_void> =
    core::sync::atomic::AtomicPtr::new(core::ptr::null_mut());
#[cfg(not(target_vendor = "apple"))]
static WORKER: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

// SAFETY: dispatch/once.h, pthread.h and stdlib.h on LP64. compositor_abi.c
// checks the opaque storage bounds against both platforms.
unsafe extern "C" {
    #[cfg(target_vendor = "apple")]
    fn dispatch_once_f(
        predicate: *mut isize,
        ctx: *mut c_void,
        init: unsafe extern "C" fn(*mut c_void),
    );
    fn malloc(size: usize) -> *mut c_void;
    fn free(ptr: *mut c_void);
    fn pthread_attr_init(attr: *mut Attributes) -> i32;
    fn pthread_attr_setdetachstate(attr: *mut Attributes, state: i32) -> i32;
    fn pthread_attr_setstacksize(attr: *mut Attributes, size: usize) -> i32;
    fn pthread_attr_destroy(attr: *mut Attributes) -> i32;
    fn pthread_create(
        id: *mut ThreadId,
        attr: *const Attributes,
        run: Thread,
        arg: *mut c_void,
    ) -> i32;
    fn pthread_equal(a: ThreadId, b: ThreadId) -> i32;
    fn pthread_self() -> ThreadId;
    #[cfg(target_vendor = "apple")]
    fn pthread_setname_np(name: *const c_char) -> i32;
}

struct Start<T> {
    name: *const c_char,
    #[cfg(target_vendor = "apple")]
    priority: i32,
    job: T,
}

/// # Safety
/// Only the pthread entry may take its initialized Start<T>, exactly once.
/// The native entry, name and payload must outlive their uses.
pub(super) unsafe fn take<T>(arg: *mut c_void) -> T {
    // SAFETY: Successful creation transfers the allocation exclusively.
    // Its contents refer only to storage owned outside the start record.
    let start = unsafe {
        let start = arg.cast::<Start<T>>().read();
        free(arg);
        start
    };
    #[cfg(target_vendor = "apple")]
    // SAFETY: The caller supplies a stable NUL-terminated thread name.
    unsafe {
        pthread_setname_np(start.name);
    }
    #[cfg(not(target_vendor = "apple"))]
    let _ = start.name;
    #[cfg(target_vendor = "apple")]
    priority::inherit(start.priority);
    start.job
}

/// # Safety
/// The caller lends a stable NUL-terminated name and transfers the job on
/// success. The entry must take exactly one Start<T> on the new thread.
/// The id destination stays writable until pthread_create returns.
unsafe fn spawn<T: Copy>(name: *const c_char, job: T, entry: Thread, id: *mut ThreadId) -> bool {
    const { assert!(align_of::<Start<T>>() <= align_of::<u64>()) }
    // SAFETY: malloc returns suitably aligned storage or null.
    let Some(record) = NonNull::new(unsafe { malloc(size_of::<Start<T>>()) }.cast::<Start<T>>())
    else {
        return false;
    };
    let mut storage = MaybeUninit::<Attributes>::uninit();
    let attrs = storage.as_mut_ptr();
    // SAFETY: The attributes and thread-id destination outlive pthread_create.
    // WORKER has a single writer before RUNNING publishes it. No access to
    // the start record follows success, even if the thread has already exited.
    unsafe {
        record.write(Start {
            name,
            #[cfg(target_vendor = "apple")]
            priority: priority::fixed_priority(),
            job,
        });
        pthread_attr_init(attrs);
        pthread_attr_setdetachstate(attrs, DETACHED);
        pthread_attr_setstacksize(attrs, STACK_SIZE);
        let ok = pthread_create(id, attrs, entry, record.as_ptr().cast()) == 0;
        pthread_attr_destroy(attrs);
        if !ok {
            free(record.as_ptr().cast());
        }
        ok
    }
}

/// # Safety
/// Call once with the matching entry and process-lifetime job supplied to start.
unsafe fn launch<T: Copy>(entry: Thread, job: T) {
    // SAFETY: This is the only creator of the process-lifetime ring.
    if !unsafe { super::create_ring() } {
        return;
    }
    let name = c"pectin.graphics.stream".as_ptr();
    let id = WORKER.as_ptr();
    // SAFETY: The matching pthread entry takes a Start<T> on launch.
    if unsafe { spawn(name, job, entry, id) } {
        RUNNING.store(true, Release);
    }
}

#[cfg(target_vendor = "apple")]
/// # Safety
/// Only dispatch_once_f may call this with the live consumer supplied to start.
unsafe extern "C" fn start_once<T: Copy>(ctx: *mut c_void) {
    // SAFETY: start lends this exact entry and job for the synchronous callback.
    let (entry, job) = unsafe { ctx.cast::<(Thread, T)>().read() };
    // SAFETY: libdispatch admits exactly one caller with the matched job.
    unsafe { launch(entry, job) };
}

/// # Safety
/// Supply a process-lifetime consumer. The entry must take its Start<T>
/// exactly once and the job must remain valid on the detached worker.
pub(super) unsafe fn start<T: Copy>(entry: Thread, job: T) -> bool {
    #[cfg(target_vendor = "apple")]
    {
        let mut consumer = (entry, job);
        // SAFETY: libdispatch exclusively manages the static predicate. The
        // synchronous callback copies the job before a detached worker can run.
        unsafe { dispatch_once_f(ONCE.as_ptr(), (&raw mut consumer).cast(), start_once::<T>) };
    }
    #[cfg(not(target_vendor = "apple"))]
    // SAFETY: The startup mutex admits a single attempt with this entry and job.
    super::linux::once(|| unsafe { launch(entry, job) });
    RUNNING.load(Acquire)
}

pub(super) fn on_worker() -> bool {
    // SAFETY: Release/acquire publishes the process-lifetime worker handle
    // before the first read, including on the newly created thread.
    RUNNING.load(Acquire) && unsafe { pthread_equal(pthread_self(), WORKER.load(Relaxed)) != 0 }
}

/// # Safety
/// Supply the Objective-C tint entry and a retained device. The caller
/// releases the reference only if thread creation fails.
// SAFETY: Unique tint.h launcher. The native entry owns each autorelease pool.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_tint_start(entry: Thread, device: *mut c_void) -> bool {
    let mut id = MaybeUninit::uninit();
    // SAFETY: rv_tint_main takes the device before starting the wait loop.
    unsafe {
        spawn(
            c"pectin.graphics.tint".as_ptr(),
            device,
            entry,
            id.as_mut_ptr(),
        )
    }
}

/// # Safety
/// Call once on the thread launched by pectin_tint_start with its argument.
// SAFETY: Unique tint.h entry for the initialized device transfer.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_tint_device(start: *mut c_void) -> *mut c_void {
    // SAFETY: The launcher supplies a Start<*mut c_void> to this thread.
    unsafe { take(start) }
}
