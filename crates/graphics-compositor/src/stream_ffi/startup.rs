//! Synchronous libdispatch initialization and detached pthread ownership.
//! The stream worker and auxiliary Metal threads inherit the caller's fixed
//! priority because WindowServer may wait for either of them.

use super::{Thread, replay};
use core::ffi::{c_char, c_void};
use core::mem::MaybeUninit;
use core::ptr::NonNull;
use core::sync::atomic::{AtomicBool, AtomicIsize, Ordering::*};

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

static ONCE: AtomicIsize = AtomicIsize::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);
#[cfg(target_vendor = "apple")]
static WORKER: core::sync::atomic::AtomicPtr<c_void> =
    core::sync::atomic::AtomicPtr::new(core::ptr::null_mut());
#[cfg(not(target_vendor = "apple"))]
static WORKER: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

// SAFETY: dispatch/once.h, pthread.h and stdlib.h on LP64. stream_abi.c
// checks the opaque storage bounds and supplies the Mach policy accessors.
// The Linux fixture exports the same synchronous once signature.
unsafe extern "C" {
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
    safe fn pectin_stream_fixed_priority() -> i32;
    safe fn pectin_stream_set_fixed() -> u32;
    fn pectin_stream_precedence(thread: u32, importance: i32);
}

#[derive(Clone, Copy)]
pub(super) enum Job {
    Replay(&'static replay::Ops),
    #[cfg(any(feature = "comparison", feature = "compiler-test"))]
    Callback(super::Run),
    Auxiliary(Thread, *mut c_void),
}

struct Start {
    name: *const c_char,
    priority: i32,
    job: Job,
}

fn inherit_priority(wanted: i32) {
    if wanted != 0 {
        let thread = pectin_stream_set_fixed();
        let current = pectin_stream_fixed_priority();
        if current != 0 && current != wanted {
            // SAFETY: The port names this thread. Both values are live Mach
            // round-robin priorities measured before scheduling the work.
            unsafe { pectin_stream_precedence(thread, wanted - current) };
        }
    }
}

/// # Safety
/// Only pthread_create may transfer one fully initialized Start here.
/// The native entry, name and payload must outlive their uses.
unsafe extern "C" fn thread_main(arg: *mut c_void) -> *mut c_void {
    // SAFETY: Successful creation transfers the allocation exclusively.
    // Its contents refer only to storage owned outside the start record.
    let start = unsafe {
        let start = arg.cast::<Start>().read();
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
    inherit_priority(start.priority);
    // SAFETY: The once callback creates the only consumer after installing
    // the ring and wake semaphore. The auxiliary entry owns its own argument.
    unsafe {
        match start.job {
            Job::Replay(ops) => replay::consume(ops),
            #[cfg(any(feature = "comparison", feature = "compiler-test"))]
            Job::Callback(run) => super::consume_loop(|op| run(op)),
            Job::Auxiliary(run, arg) => run(arg),
        }
    }
}

/// # Safety
/// The caller lends a stable NUL-terminated name and transfers the job on
/// success. Only the stream's once callback can launch a consumer.
pub(super) unsafe fn spawn(name: *const c_char, job: Job) -> bool {
    // SAFETY: malloc returns suitably aligned storage or null.
    let Some(record) = NonNull::new(unsafe { malloc(size_of::<Start>()) }.cast::<Start>()) else {
        return false;
    };
    let mut auxiliary = MaybeUninit::<ThreadId>::uninit();
    let id = match job {
        Job::Auxiliary(..) => auxiliary.as_mut_ptr(),
        _ => WORKER.as_ptr(),
    };
    let mut storage = MaybeUninit::<Attributes>::uninit();
    let attrs = storage.as_mut_ptr();
    // SAFETY: The attributes and thread-id destination outlive pthread_create.
    // WORKER has a single writer before RUNNING publishes it. No access to
    // the start record follows success, even if the thread has already exited.
    unsafe {
        record.write(Start {
            name,
            priority: pectin_stream_fixed_priority(),
            job,
        });
        pthread_attr_init(attrs);
        pthread_attr_setdetachstate(attrs, DETACHED);
        pthread_attr_setstacksize(attrs, STACK_SIZE);
        let ok = pthread_create(id, attrs, thread_main, record.as_ptr().cast()) == 0;
        pthread_attr_destroy(attrs);
        if !ok {
            free(record.as_ptr().cast());
        }
        ok
    }
}

/// # Safety
/// Only dispatch_once_f may call this with the live consumer supplied to start.
unsafe extern "C" fn start_once(ctx: *mut c_void) {
    // SAFETY: The caller supplies a Copy job for this synchronous callback.
    let job = unsafe { ctx.cast::<Job>().read() };
    // SAFETY: This is the only creator of the process-lifetime ring.
    if unsafe { super::create_ring() && spawn(c"pectin.graphics.stream".as_ptr(), job) } {
        RUNNING.store(true, Release);
    }
}

/// # Safety
/// Supply a process-lifetime consumer, never an auxiliary thread.
pub(super) unsafe fn start(mut job: Job) -> bool {
    // SAFETY: libdispatch exclusively manages the static predicate. The
    // synchronous callback copies the job before a detached worker can run.
    unsafe { dispatch_once_f(ONCE.as_ptr(), (&raw mut job).cast(), start_once) };
    RUNNING.load(Acquire)
}

pub(super) fn on_worker() -> bool {
    // SAFETY: Release/acquire publishes the process-lifetime worker handle
    // before the first read, including on the newly created thread.
    RUNNING.load(Acquire) && unsafe { pthread_equal(pthread_self(), WORKER.load(Relaxed)) != 0 }
}
