//! Native stream.h boundary. The recorder owns unpublished bytes until end.
//! The consumer owns published records until it advances TAIL.
#![allow(
    unsafe_code,
    reason = "C ring storage and callbacks shared with WindowServer"
)]

#[cfg(not(target_vendor = "apple"))]
mod linux;
mod replay;
mod startup;
#[cfg(test)]
mod tests;
#[cfg(not(test))]
mod tint;

use self::startup::on_worker;
use crate::locks::{self, Condition, Mutex, StreamLock};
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
type Thread = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
static RING_BASE: AtomicPtr<u8> = AtomicPtr::new(null_mut());
static WAKE: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static PENDING_END: AtomicU64 = AtomicU64::new(0);

// Recording and consumption keep distinct locks. Only the pthread
// mutex participates in waits on the completion condition.
static mut RECORD_LOCK: StreamLock = locks::STREAM_LOCK;
static mut STATE_LOCK: StreamLock = locks::STREAM_LOCK;
static mut DONE_LOCK: Mutex = locks::MUTEX;
static mut DONE: Condition = locks::CONDITION;

// SAFETY: compositor_abi.c checks the LP64 fields and native lock
// initializers. These signatures match stdlib.h, pthread.h, os/lock.h,
// time.h and dispatch/semaphore.h.
unsafe extern "C" {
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
    #[cfg(target_vendor = "apple")]
    fn dispatch_semaphore_create(value: isize) -> *mut c_void;
    #[cfg(target_vendor = "apple")]
    fn dispatch_semaphore_signal(semaphore: *mut c_void) -> isize;
    #[cfg(target_vendor = "apple")]
    fn dispatch_semaphore_wait(semaphore: *mut c_void, deadline: u64) -> isize;
}

// The Linux fixture uses pthread mutexes for both unfair locks.
#[cfg(not(target_vendor = "apple"))]
use {
    linux::now_ns, pthread_mutex_lock as os_unfair_lock_lock,
    pthread_mutex_unlock as os_unfair_lock_unlock,
};

#[cfg(target_vendor = "apple")]
fn now_ns() -> u64 {
    const CLOCK_UPTIME_RAW: u32 = 8;
    // SAFETY: The native adapter checks this clock ID against the SDK.
    unsafe { clock_gettime_nsec_np(CLOCK_UPTIME_RAW) }
}

fn pause() {
    #[cfg(target_arch = "aarch64")]
    // SAFETY: The ARM instruction synchronization barrier is available in user mode.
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
            let wake = WAKE.load(Relaxed);
            #[cfg(target_vendor = "apple")]
            dispatch_semaphore_signal(wake);
            #[cfg(not(target_vendor = "apple"))]
            linux::sem_post(wake);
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
            linux::sleep(wake);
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
                pthread_mutex_lock((&raw mut DONE_LOCK).cast());
                pthread_cond_broadcast((&raw mut DONE).cast());
                pthread_mutex_unlock((&raw mut DONE_LOCK).cast());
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
                os_unfair_lock_lock((&raw mut STATE_LOCK).cast());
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
            os_unfair_lock_unlock((&raw mut STATE_LOCK).cast());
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
    #[cfg(target_vendor = "apple")]
    // SAFETY: Only this once callback creates the semaphore, before use.
    let wake = unsafe { dispatch_semaphore_create(0) };
    #[cfg(not(target_vendor = "apple"))]
    // SAFETY: The startup mutex protects the one initialization attempt.
    let wake = unsafe { linux::create_semaphore() };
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
        pthread_mutex_lock((&raw mut DONE_LOCK).cast());
    }
    WAITING.fetch_add(1, SeqCst);
    while TAIL.0.load(SeqCst) < position {
        // SAFETY: done_lock is held and the wait reacquires it before returning.
        unsafe {
            pthread_cond_wait((&raw mut DONE).cast(), (&raw mut DONE_LOCK).cast());
        }
    }
    WAITING.fetch_sub(1, SeqCst);
    // SAFETY: This thread still owns done_lock, including after a wait.
    unsafe {
        pthread_mutex_unlock((&raw mut DONE_LOCK).cast());
    }
}

/// # Safety
/// Start must have succeeded. Only producers may reserve records. Use
/// nonzero kinds, keep objects valid through consumption and write only
/// the requested bytes before calling end on the same thread.
unsafe fn begin(kind: u32, object: *mut c_void, bytes: usize) -> *mut c_void {
    let Some(size) = record_size(bytes) else {
        return null_mut();
    };
    // SAFETY: The caller has no outstanding reservation. A successful
    // reservation holds this native lock until the matching end call.
    unsafe {
        os_unfair_lock_lock((&raw mut RECORD_LOCK).cast());
    }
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
unsafe fn end(signal: bool) {
    HEAD.0.store(PENDING_END.load(Relaxed), SeqCst);
    // SAFETY: The matching reservation acquired the record lock.
    unsafe {
        os_unfair_lock_unlock((&raw mut RECORD_LOCK).cast());
    }
    if signal {
        wake();
    }
}

fn lock() {
    if !on_worker() {
        LOOKING.fetch_add(1, SeqCst);
        // SAFETY: The state lock remains live until process exit.
        unsafe {
            os_unfair_lock_lock((&raw mut STATE_LOCK).cast());
        }
        LOOKING.fetch_sub(1, SeqCst);
    }
}

/// # Safety
/// The caller must hold the state lock.
unsafe fn unlock() {
    if !on_worker() {
        // SAFETY: This thread owns the state lock until this release.
        unsafe {
            os_unfair_lock_unlock((&raw mut STATE_LOCK).cast());
        }
    }
}

fn drain() {
    wait_until(position());
}

// SAFETY: Each symbol is the unique definition of its stream.h declaration.
macro_rules! exports {
    ($($item:item)*) => { $(#[unsafe(no_mangle)] $item)* };
}

exports! {
    extern "C" fn mf_stream_here() -> bool {
        on_worker()
    }
    extern "C" fn mf_stream_position() -> u64 {
        position()
    }
    extern "C" fn mf_stream_drain() {
        drain();
    }
    extern "C" fn mf_stream_wait(position: u64) {
        wait_until(position);
    }
    /// # Safety
    /// Follow the stream.h reservation, object lifetime and publication rules.
    unsafe extern "C" fn mf_stream_begin(kind: u32, object: *mut c_void, bytes: usize) -> *mut c_void {
        // SAFETY: The producer supplies the initialized stream and a valid record.
        unsafe { begin(kind, object, bytes) }
    }
    /// # Safety
    /// Finish this thread's live reservation after releasing all payload access.
    unsafe extern "C" fn mf_stream_end(signal: bool) {
        // SAFETY: The caller holds the reservation until this publication.
        unsafe { end(signal) }
    }
    extern "C" fn mf_stream_lock() {
        lock();
    }
    /// # Safety
    /// The caller holds the stream state lock.
    unsafe extern "C" fn mf_stream_unlock() {
        // SAFETY: Release this thread's state lock.
        unsafe { unlock() }
    }
}
