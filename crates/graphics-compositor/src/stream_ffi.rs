//! Native stream.h boundary. The recorder owns unpublished bytes until end.
//! The consumer owns published records until it advances TAIL.
#![allow(
    unsafe_code,
    reason = "C ring storage and callbacks shared with WindowServer"
)]

mod replay;
mod startup;
mod tint;

use self::startup::on_worker;
use crate::stream::*;
use core::ffi::c_void;
use core::ptr::{null, null_mut};
use core::sync::atomic::{AtomicPtr, AtomicU64, Ordering::*};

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
#[cfg(any(feature = "comparison", feature = "compiler-test"))]
type Run = unsafe extern "C" fn(*const Op) -> bool;
type Thread = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
static RING_BASE: AtomicPtr<u8> = AtomicPtr::new(null_mut());
static WAKE: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static PENDING_END: AtomicU64 = AtomicU64::new(0);

#[repr(C)]
struct Locks {
    record: *mut c_void,
    state: *mut c_void,
    done_lock: *mut c_void,
    done: *mut c_void,
}
const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Locks>() == 32 && align_of::<Locks>() == 8);
    assert!(offset_of!(Locks, record) == 0 && offset_of!(Locks, state) == 8);
    assert!(offset_of!(Locks, done_lock) == 16 && offset_of!(Locks, done) == 24);
};

// SAFETY: stream_abi.c checks the LP64 layout and initializes the locks
// for the life of the process. These signatures match stdlib.h, pthread.h,
// os/lock.h, time.h and dispatch/semaphore.h or the Linux stream fixture.
unsafe extern "C" {
    #[link_name = "pectin_stream_locks"]
    static LOCKS: Locks;
    fn aligned_alloc(alignment: usize, size: usize) -> *mut u8;
    fn pthread_mutex_lock(lock: *mut c_void) -> i32;
    fn pthread_mutex_unlock(lock: *mut c_void) -> i32;
    fn pthread_cond_wait(cond: *mut c_void, lock: *mut c_void) -> i32;
    fn pthread_cond_broadcast(cond: *mut c_void) -> i32;
    #[cfg(target_vendor = "apple")]
    fn os_unfair_lock_lock(lock: *mut c_void);
    #[cfg(target_vendor = "apple")]
    fn os_unfair_lock_unlock(lock: *mut c_void);
    #[cfg(target_vendor = "apple")]
    fn clock_gettime_nsec_np(clock: u32) -> u64;
    #[cfg(not(target_vendor = "apple"))]
    #[link_name = "pectin_stream_time"]
    safe fn now_ns() -> u64;
    #[cfg_attr(not(target_vendor = "apple"), link_name = "pectin_stream_semaphore")]
    fn dispatch_semaphore_create(value: isize) -> *mut c_void;
    #[cfg_attr(not(target_vendor = "apple"), link_name = "pectin_stream_signal")]
    fn dispatch_semaphore_signal(semaphore: *mut c_void) -> isize;
    #[cfg(target_vendor = "apple")]
    fn dispatch_semaphore_wait(semaphore: *mut c_void, deadline: u64) -> isize;
    #[cfg(not(target_vendor = "apple"))]
    fn pectin_stream_sleep(semaphore: *mut c_void);
}

// The fixture's os/lock.h uses pthread mutexes for both unfair locks.
#[cfg(not(target_vendor = "apple"))]
use {pthread_mutex_lock as os_unfair_lock_lock, pthread_mutex_unlock as os_unfair_lock_unlock};

#[cfg(target_vendor = "apple")]
fn now_ns() -> u64 {
    const CLOCK_UPTIME_RAW: u32 = 8;
    // SAFETY: The native adapter checks this clock ID against the SDK.
    unsafe { clock_gettime_nsec_np(CLOCK_UPTIME_RAW) }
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
            dispatch_semaphore_signal(WAKE.load(Relaxed));
        }
    }
}

fn idle(tail: u64) {
    let start = now_ns();
    while now_ns().wrapping_sub(start) < IDLE_NS {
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
            let wake = WAKE.load(Relaxed);
            #[cfg(target_vendor = "apple")]
            dispatch_semaphore_wait(wake, u64::MAX); // DISPATCH_TIME_FOREVER
            #[cfg(not(target_vendor = "apple"))]
            pectin_stream_sleep(wake);
        }
    }
}

// Only the worker owns this cursor. A returned record pins its published
// bytes and holds the state lock until finish. No Rust borrow spans a
// native encoder call.
#[derive(Default)]
struct Consumer {
    tail: u64,
}

struct Record {
    op: *const Op,
    size: u32,
    kind: u32,
}

impl Consumer {
    fn advance(&mut self, size: u32) {
        self.tail = self.tail.wrapping_add(size.into());
        TAIL.0.store(self.tail, SeqCst);
        if WAITING.load(SeqCst) != 0 {
            // SAFETY: The condition and its mutex live for the process.
            // Hold the same mutex as wait_until across the broadcast.
            unsafe {
                pthread_mutex_lock(LOCKS.done_lock);
                pthread_cond_broadcast(LOCKS.done);
                pthread_mutex_unlock(LOCKS.done_lock);
            }
        }
    }

    /// # Safety
    /// Only the unique consumer may call this, after ring and semaphore
    /// creation and after finishing any previous record.
    unsafe fn acquire(&mut self) -> Record {
        loop {
            if HEAD.0.load(Acquire) == self.tail {
                idle(self.tail);
                continue;
            }
            let op = slot(self.tail);
            // SAFETY: Acquiring HEAD publishes the header. No writer can
            // reuse these bytes until this thread advances TAIL.
            let (size, kind) = unsafe { ((*op).bytes, (*op).kind) };
            if kind == 0 {
                self.advance(size);
                continue;
            }
            for _ in 0..PAUSES {
                if LOOKING.load(Relaxed) == 0 {
                    break;
                }
                pause();
            }
            // SAFETY: The worker released the native state lock in finish
            // before acquiring another record.
            unsafe {
                os_unfair_lock_lock(LOCKS.state);
            }
            return Record { op, size, kind };
        }
    }

    /// # Safety
    /// Finish the acquired record on this same thread, exactly once.
    /// Relinquish all payload access before allowing the tail to advance.
    unsafe fn finish(&mut self, size: u32, done: bool) {
        // SAFETY: acquire returned with the state lock held.
        unsafe {
            os_unfair_lock_unlock(LOCKS.state);
        }
        if done {
            self.advance(size);
        } else {
            for _ in 0..PAUSES {
                pause();
            }
        }
    }
}

/// # Safety
/// Run only inside the stream's once callback, before starting any worker.
unsafe fn create_ring() -> bool {
    // SAFETY: 4 MiB is a multiple of 16 KiB. The stream has process lifetime.
    let base = unsafe { aligned_alloc(16384, RING as usize) };
    RING_BASE.store(base, Relaxed);
    // SAFETY: Only this once callback creates the semaphore, before use.
    let wake = unsafe { dispatch_semaphore_create(0) };
    WAKE.store(wake, Relaxed);
    !wake.is_null() && !base.is_null()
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
    let start = now_ns();
    while now_ns().wrapping_sub(start) < WAIT_NS {
        if TAIL.0.load(Acquire) >= position {
            return;
        }
        pause();
    }
    // SAFETY: done_lock is statically initialized before any waiter.
    unsafe {
        pthread_mutex_lock(LOCKS.done_lock);
    }
    WAITING.fetch_add(1, SeqCst);
    while TAIL.0.load(SeqCst) < position {
        // SAFETY: done_lock is held and the wait reacquires it before returning.
        unsafe {
            pthread_cond_wait(LOCKS.done, LOCKS.done_lock);
        }
    }
    WAITING.fetch_sub(1, SeqCst);
    // SAFETY: This thread still owns done_lock, including after a wait.
    unsafe {
        pthread_mutex_unlock(LOCKS.done_lock);
    }
}

// SAFETY: All names and signatures below are the sole definitions of the
// corresponding declarations in stream.h in the production library.
macro_rules! exports {
    ($($item:item)*) => { $(#[unsafe(no_mangle)] $item)* };
}
exports! {
    /// # Safety
    /// Supply a non-null callback valid for the process lifetime. It may
    /// inspect records only during the call and must not record recursively.
    #[cfg(any(feature = "comparison", feature = "compiler-test"))]
    unsafe extern "C" fn mf_stream_start(run: Run) -> bool {
        // SAFETY: The process-lifetime callback borrows each published record.
        unsafe { startup::start(startup::Job::Callback(run)) }
    }
    extern "C" fn mf_stream_here() -> bool {
        on_worker()
    }
    #[cfg(any(feature = "comparison", feature = "compiler-test"))]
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
    #[cfg(any(feature = "comparison", feature = "compiler-test"))]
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
        // SAFETY: The caller has no outstanding reservation. A successful
        // reservation holds this native lock until the matching end call.
        unsafe { os_unfair_lock_lock(LOCKS.record); }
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
        unsafe { os_unfair_lock_unlock(LOCKS.record); }
        if signal {
            wake();
        }
    }
    extern "C" fn mf_stream_lock() {
        if !on_worker() {
            LOOKING.fetch_add(1, SeqCst);
            // SAFETY: The state lock remains live until process exit.
            unsafe { os_unfair_lock_lock(LOCKS.state); }
            LOOKING.fetch_sub(1, SeqCst);
        }
    }
    /// # Safety
    /// The caller must hold the state lock.
    unsafe extern "C" fn mf_stream_unlock() {
        if !on_worker() {
            // SAFETY: This thread owns the state lock until this release.
            unsafe { os_unfair_lock_unlock(LOCKS.state); }
        }
    }
}
