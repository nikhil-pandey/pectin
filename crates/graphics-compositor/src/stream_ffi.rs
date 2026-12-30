//! Native stream.h boundary. The recorder owns unpublished bytes until end.
//! The consumer owns published records until it advances TAIL.
#![allow(
    unsafe_code,
    reason = "C ring storage and callbacks shared with WindowServer"
)]

mod replay;

use crate::stream::*;
use core::ffi::{c_char, c_void};
use core::ptr::{null, null_mut};
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering::*};

#[repr(C)]
struct Op {
    bytes: u32,
    kind: u32,
    object: *mut c_void,
}
const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Op>() == HEADER as usize && align_of::<Op>() == 8);
    assert!(offset_of!(Op, bytes) == 0 && offset_of!(Op, kind) == 4);
    assert!(offset_of!(Op, object) == 8);
};
type Run = unsafe extern "C" fn(*const Op) -> bool;
type Thread = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
static RING_BASE: AtomicPtr<u8> = AtomicPtr::new(null_mut());
static PENDING_END: AtomicU64 = AtomicU64::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);

// SAFETY: These signatures match stream_abi.c and stdlib.h. Lock and
// semaphore storage is process-global and never relocated or destroyed.
unsafe extern "C" {
    fn aligned_alloc(alignment: usize, size: usize) -> *mut u8;
    fn pectin_stream_once(ctx: *mut c_void, init: unsafe extern "C" fn(*mut c_void));
    fn pectin_stream_thread(
        worker: bool,
        name: *const c_char,
        run: Thread,
        arg: *mut c_void,
    ) -> bool;
    safe fn pectin_stream_time() -> u64;
    safe fn pectin_stream_record_lock();
    fn pectin_stream_record_unlock();
    safe fn pectin_stream_state_lock();
    fn pectin_stream_state_unlock();
    safe fn pectin_stream_done_lock();
    fn pectin_stream_done_unlock();
    fn pectin_stream_wait();
    safe fn pectin_stream_notify();
    fn pectin_stream_semaphore() -> bool;
    fn pectin_stream_signal();
    fn pectin_stream_sleep();
    fn pectin_stream_here() -> bool;
}

fn pause() {
    #[cfg(target_arch = "aarch64")]
    // SAFETY: User-mode instruction synchronization barrier, as in stream.c.
    unsafe {
        core::arch::asm!("isb", options(nostack, preserves_flags))
    }
    #[cfg(not(target_arch = "aarch64"))]
    core::hint::spin_loop();
}

fn slot(at: u64) -> *mut Op {
    RING_BASE
        .load(Relaxed)
        .wrapping_add((at % RING) as usize)
        .cast()
}

fn wake() {
    if wake_needed() {
        // SAFETY: Only the worker can set ASLEEP, after semaphore creation.
        unsafe {
            pectin_stream_signal();
        }
    }
}

fn idle(tail: u64) {
    let start = pectin_stream_time();
    while pectin_stream_time().wrapping_sub(start) < IDLE_NS {
        for _ in 0..16 {
            if HEAD.0.load(Acquire) != tail {
                return;
            }
            pause();
        }
    }
    if should_sleep(tail) {
        // SAFETY: Only the worker calls idle, after semaphore creation.
        unsafe {
            pectin_stream_sleep();
        }
    }
}

/// # Safety
/// Start once with a live ring, semaphore and non-null process-lifetime Run
/// callback. No other consumer may access this ring.
unsafe extern "C" fn consume(ctx: *mut c_void) -> *mut c_void {
    // SAFETY: start_once forwards the original function pointer unchanged.
    let run = unsafe { core::mem::transmute::<*mut c_void, Run>(ctx) };
    // SAFETY: The registered consumer borrows each published record only
    // under the state lock. The worker exclusively owns TAIL.
    unsafe { consume_loop(|op| run(op)) }
}

/// # Safety
/// Run only on the unique consumer with a live ring and semaphore. Run
/// borrows the record during the call and must not record recursively.
unsafe fn consume_loop(mut run: impl FnMut(*const Op) -> bool) -> ! {
    let mut tail = 0u64;
    loop {
        if HEAD.0.load(Acquire) == tail {
            idle(tail);
            continue;
        }
        let op = slot(tail);
        // SAFETY: Acquiring HEAD publishes this record. No writer can reuse
        // its bytes until this thread advances TAIL below.
        let (size, kind) = unsafe { ((*op).bytes, (*op).kind) };
        if kind != 0 {
            for _ in 0..PAUSES {
                if LOOKING.load(Relaxed) == 0 {
                    break;
                }
                pause();
            }
            pectin_stream_state_lock();
            let done = run(op);
            // SAFETY: This thread owns the state lock until this release.
            unsafe {
                pectin_stream_state_unlock();
            }
            if !done {
                for _ in 0..PAUSES {
                    pause();
                }
                continue;
            }
        }
        tail = tail.wrapping_add(size.into());
        TAIL.0.store(tail, SeqCst);
        if WAITING.load(SeqCst) != 0 {
            pectin_stream_done_lock();
            pectin_stream_notify();
            // SAFETY: This thread still owns done_lock, including after a wait.
            unsafe {
                pectin_stream_done_unlock();
            }
        }
    }
}

/// # Safety
/// Only dispatch_once_f may call this with the Run pointer from mf_stream_start.
unsafe extern "C" fn start_once(ctx: *mut c_void) {
    // SAFETY: dispatch_once_f forwards the generic process-lifetime Run.
    unsafe { start_worker(ctx, consume) }
}

/// # Safety
/// Run inside the stream's dispatch_once_f. The worker and its matching
/// context must remain valid throughout the life of the process.
unsafe fn start_worker(ctx: *mut c_void, worker: Thread) {
    // SAFETY: 4 MiB is a multiple of 16 KiB. The stream has process lifetime.
    let base = unsafe { aligned_alloc(16384, RING as usize) };
    RING_BASE.store(base, Relaxed);
    // SAFETY: Only this once callback creates the semaphore, before use.
    if !unsafe { pectin_stream_semaphore() } || base.is_null() {
        return;
    }
    // SAFETY: The name is static and the callback outlives the detached worker.
    if unsafe { pectin_stream_thread(true, c"pectin.graphics.stream".as_ptr(), worker, ctx) } {
        RUNNING.store(true, Release);
    }
}

fn on_worker() -> bool {
    // SAFETY: The release store publishes the process-lifetime worker handle.
    RUNNING.load(Acquire) && unsafe { pectin_stream_here() }
}

fn position() -> u64 {
    HEAD.0.load(SeqCst)
}

/// # Safety
/// Called by the consumer only for a published record under the state
/// lock. The returned record is borrowed until the consumer advances.
unsafe fn next(op: *const Op) -> *const Op {
    let offset = op.addr().wrapping_sub(RING_BASE.load(Relaxed).addr());
    // SAFETY: The callback borrows this header until the worker advances.
    let mut at = following(offset as u64, unsafe { (*op).bytes });
    while at < HEAD.0.load(Acquire) {
        let next = slot(at);
        // SAFETY: HEAD publishes subsequent records, including padding.
        let (kind, size) = unsafe { ((*next).kind, (*next).bytes) };
        if kind != 0 {
            return next;
        }
        at = at.wrapping_add(size.into());
    }
    null()
}

fn wait_until(position: u64) {
    if TAIL.0.load(Acquire) >= position || on_worker() {
        return;
    }
    AWAITED.fetch_max(position, SeqCst);
    wake();
    let start = pectin_stream_time();
    while pectin_stream_time().wrapping_sub(start) < WAIT_NS {
        if TAIL.0.load(Acquire) >= position {
            return;
        }
        pause();
    }
    pectin_stream_done_lock();
    WAITING.fetch_add(1, SeqCst);
    while TAIL.0.load(SeqCst) < position {
        // SAFETY: done_lock is held and the wait reacquires it before returning.
        unsafe {
            pectin_stream_wait();
        }
    }
    WAITING.fetch_sub(1, SeqCst);
    // SAFETY: This thread still owns done_lock, including after a wait.
    unsafe {
        pectin_stream_done_unlock();
    }
}

// SAFETY: All names and signatures below are the sole definitions of the
// corresponding declarations in stream.h in the production library.
macro_rules! exports {
    ($($item:item)*) => { $(#[unsafe(no_mangle)] $item)* };
}
exports! {
    /// # Safety
    /// Supply a non-null entry point, stable NUL-terminated name and an
    /// argument valid for the detached thread's use.
    unsafe extern "C" fn mf_thread_start(name: *const c_char, run: Thread, arg: *mut c_void) -> bool {
        // SAFETY: The caller supplies a detached-thread entry point and context.
        unsafe { pectin_stream_thread(false, name, run, arg) }
    }
    /// # Safety
    /// Supply a non-null callback valid for the process lifetime. It may
    /// inspect records only during the call and must not record recursively.
    unsafe extern "C" fn mf_stream_start(run: Run) -> bool {
        // SAFETY: The synchronous once block forwards the function pointer as
        // its context, as supported by both Darwin targets.
        unsafe {
            pectin_stream_once(run as *mut c_void, start_once);
        }
        RUNNING.load(Acquire)
    }
    extern "C" fn mf_stream_here() -> bool {
        on_worker()
    }
    extern "C" fn mf_stream_awaited() -> bool {
        awaited()
    }
    extern "C" fn mf_stream_position() -> u64 {
        position()
    }
    extern "C" fn mf_stream_drain() {
        wait_until(position());
    }
    extern "C" fn mf_stream_wait(position: u64) {
        wait_until(position);
    }
    /// # Safety
    /// Called by the consumer only, for a live record in its current window.
    unsafe extern "C" fn mf_stream_next(op: *const Op) -> *const Op {
        // SAFETY: Only the current consumer may inspect later records.
        unsafe { next(op) }
    }
    /// # Safety
    /// Start must have succeeded. Only producers may reserve records. Use
    /// nonzero kinds, keep objects valid through consumption and write only
    /// the requested bytes before calling end on the same thread.
    unsafe extern "C" fn mf_stream_begin(kind: u32, object: *mut c_void, bytes: usize) -> *mut c_void {
        let Some(size) = record_size(bytes) else {
            return null_mut();
        };
        pectin_stream_record_lock();
        let mut at = HEAD.0.load(Relaxed);
        let skip = padding(at, size);
        if skip != 0 {
            let end = at.wrapping_add(skip.into());
            if end > RING {
                wait_until(end - RING);
            }
            // SAFETY: A multiple of 16 bytes remains and the consumer is
            // finished with this range. Publish a skip record before wrapping.
            unsafe {
                slot(at).write(Op {
                    bytes: skip,
                    kind: 0,
                    object: null_mut(),
                });
            }
            at = end;
            HEAD.0.store(at, SeqCst);
        }
        let end = at.wrapping_add(size.into());
        if end > RING {
            wait_until(end - RING);
        }
        let op = slot(at);
        // SAFETY: The wait freed this contiguous region. The record lock
        // excludes other producers and HEAD still precedes this record.
        unsafe {
            op.write(Op {
                bytes: size,
                kind,
                object,
            });
        }
        PENDING_END.store(end, Relaxed);
        op.wrapping_add(1).cast()
    }
    /// # Safety
    /// Relinquish payload access and finish the current thread's successful reservation.
    unsafe extern "C" fn mf_stream_end(signal: bool) {
        HEAD.0.store(PENDING_END.load(Relaxed), SeqCst);
        // SAFETY: The matching reservation acquired the record lock.
        unsafe { pectin_stream_record_unlock(); }
        if signal {
            wake();
        }
    }
    extern "C" fn mf_stream_lock() {
        if !on_worker() {
            LOOKING.fetch_add(1, SeqCst);
            pectin_stream_state_lock();
            LOOKING.fetch_sub(1, SeqCst);
        }
    }
    /// # Safety
    /// The caller must hold the state lock.
    unsafe extern "C" fn mf_stream_unlock() {
        if !on_worker() {
            // SAFETY: This thread owns the state lock until this release.
            unsafe { pectin_stream_state_unlock(); }
        }
    }
}
