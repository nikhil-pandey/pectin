//! Darwin pthread backing for the provider lock and the original optional
//! ScopedIoLock checks from platform_host_test.cpp at 52d928b2.
use super::Object;
use core::mem::MaybeUninit;
use core::ptr::null_mut;
use core::sync::atomic::{AtomicPtr, AtomicU32, Ordering::Relaxed};
use std::boxed::Box;

// Darwin arm64 sys/_pthread/_pthread_types.h includes an 8-byte signature
// before the opaque payload in both types.
type Mutex = MaybeUninit<[u64; 8]>;
type Condition = MaybeUninit<[u64; 6]>;
static mut WAIT: Condition = Condition::uninit();
static CHECK: AtomicPtr<Mutex> = AtomicPtr::new(null_mut());
static ENTRIES: AtomicU32 = AtomicU32::new(0);
static EXITS: AtomicU32 = AtomicU32::new(0);

// SAFETY: Darwin pthread.h, time.h and the real ScopedIoLock in io_sync.hpp.
// The guard contains only a pointer. The complete constructor/destructor
// have no virtual bases or hidden parameters beyond their this pointer.
unsafe extern "C" {
    fn pthread_mutex_init(lock: *mut Mutex, attr: Object) -> i32;
    fn pthread_mutex_destroy(lock: *mut Mutex) -> i32;
    fn pthread_mutex_lock(lock: *mut Mutex) -> i32;
    fn pthread_mutex_unlock(lock: *mut Mutex) -> i32;
    fn pthread_cond_init(cond: *mut Condition, attr: Object) -> i32;
    fn pthread_cond_timedwait(
        cond: *mut Condition,
        lock: *mut Mutex,
        deadline: *const [i64; 2],
    ) -> i32;
    fn pthread_cond_signal(cond: *mut Condition) -> i32;
    fn pthread_cond_broadcast(cond: *mut Condition) -> i32;
    fn clock_gettime_nsec_np(clock: u32) -> u64;
    #[link_name = "_ZN6pectin8platform12ScopedIoLockC1EPNS_6IOLockE"]
    fn construct(guard: *mut MaybeUninit<*mut Mutex>, lock: *mut Mutex) -> Object;
    #[link_name = "_ZN6pectin8platform12ScopedIoLockD1Ev"]
    fn destroy(guard: *mut MaybeUninit<*mut Mutex>) -> Object;
}

fn allocate() -> *mut Mutex {
    let lock = Box::into_raw(Box::new(Mutex::uninit()));
    // SAFETY: The allocation remains stationary until pthread_mutex_destroy.
    assert_eq!(unsafe { pthread_mutex_init(lock, null_mut()) }, 0);
    lock
}

unsafe fn release(lock: *mut Mutex) {
    // SAFETY: The owner has finished using this unlocked, allocated mutex.
    unsafe {
        assert_eq!(pthread_mutex_destroy(lock), 0);
        drop(Box::from_raw(lock));
    }
}

pub(super) fn check_guard() {
    let lock = allocate();
    CHECK.store(lock, Relaxed);
    let mut guard = MaybeUninit::uninit();
    let mut empty = MaybeUninit::uninit();
    // SAFETY: Initialize the shared condition once before service registration.
    // Construct both complete native objects in aligned pointer-sized storage,
    // then destroy them in reverse order before releasing the backing lock.
    unsafe {
        assert_eq!(pthread_cond_init(&raw mut WAIT, null_mut()), 0);
        construct(&mut guard, lock);
        construct(&mut empty, null_mut());
        assert_eq!((ENTRIES.load(Relaxed), EXITS.load(Relaxed)), (1, 0));
        destroy(&mut empty);
        destroy(&mut guard);
        assert_eq!((ENTRIES.load(Relaxed), EXITS.load(Relaxed)), (1, 1));
        CHECK.store(null_mut(), Relaxed);
        release(lock);
    }
}

// SAFETY: kpi_IOLockAlloc hands ownership to the service.
#[unsafe(export_name = "kpi_IOLockAlloc")]
extern "C" fn create() -> *mut Mutex {
    allocate()
}

// SAFETY: The service returns ownership of a discarded lock once.
#[unsafe(export_name = "kpi_IOLockFree")]
unsafe extern "C" fn free(lock: *mut Mutex) {
    // SAFETY: Only an unshared allocation may be discarded.
    unsafe { release(lock) }
}

// SAFETY: The caller supplies an initialized lock for the entire operation.
#[unsafe(export_name = "kpi_IOLockLock")]
unsafe extern "C" fn acquire(lock: *mut Mutex) {
    let checked = CHECK.load(Relaxed);
    if !checked.is_null() {
        assert_eq!(lock, checked);
        assert_eq!(ENTRIES.fetch_add(1, Relaxed), 0);
        assert_eq!(EXITS.load(Relaxed), 0);
    }
    // SAFETY: The native caller keeps the mutex live.
    unsafe { pthread_mutex_lock(lock) };
}

// SAFETY: Only the current owner may unlock this mutex.
#[unsafe(export_name = "kpi_IOLockUnlock")]
unsafe extern "C" fn unlock(lock: *mut Mutex) {
    let checked = CHECK.load(Relaxed);
    if !checked.is_null() {
        assert_eq!(lock, checked);
        assert_eq!(ENTRIES.load(Relaxed), 1);
        assert_eq!(EXITS.fetch_add(1, Relaxed), 0);
    }
    // SAFETY: This thread owns the mutex.
    unsafe { pthread_mutex_unlock(lock) };
}

// SAFETY: The service passes a held lock with a real-time absolute deadline.
#[unsafe(export_name = "kpi_IOLockSleepDeadline")]
unsafe extern "C" fn sleep(lock: *mut Mutex, _: Object, deadline: u64, _: u32) -> i32 {
    const SECOND: u64 = 1_000_000_000;
    let until = [(deadline / SECOND) as i64, (deadline % SECOND) as i64];
    // SAFETY: WAIT lives throughout this invocation. Darwin timespec is two longs.
    unsafe { pthread_cond_timedwait(&raw mut WAIT, lock, &until) }
}

// SAFETY: The process-wide wait queue is initialized before startup.
#[unsafe(export_name = "kpi_IOLockWakeup")]
extern "C" fn wake(_: Object, _: Object, one: bool) {
    // SAFETY: The condition stays live across every wakeup.
    unsafe {
        if one {
            pthread_cond_signal(&raw mut WAIT);
        } else {
            pthread_cond_broadcast(&raw mut WAIT);
        }
    }
}

// SAFETY: The fixture uses wall clock nanoseconds for timed waits.
#[unsafe(export_name = "kpi_mach_absolute_time")]
extern "C" fn now() -> u64 {
    // SAFETY: Darwin CLOCK_REALTIME is zero.
    unsafe { clock_gettime_nsec_np(0) }
}

// SAFETY: now_usec supplies an exclusive output word.
#[unsafe(export_name = "kpi_clock_get_uptime")]
extern "C" fn uptime(out: &mut MaybeUninit<u64>) {
    out.write(monotonic_ns());
}

fn monotonic_ns() -> u64 {
    // SAFETY: Darwin CLOCK_MONOTONIC is six.
    unsafe { clock_gettime_nsec_np(6) }
}

pub(crate) fn now_us() -> u64 {
    monotonic_ns() / 1000
}

// SAFETY: The hosted clocks use nanoseconds directly.
#[unsafe(export_name = "kpi_nanoseconds_to_absolutetime")]
extern "C" fn to_absolute(value: u64, out: &mut MaybeUninit<u64>) {
    out.write(value);
}

// SAFETY: The hosted clocks use nanoseconds directly.
#[unsafe(export_name = "kpi_absolutetime_to_nanoseconds")]
extern "C" fn to_nanoseconds(value: u64, out: &mut MaybeUninit<u64>) {
    out.write(value);
}

pub(crate) fn delay(ms: u32) {
    std::thread::sleep(std::time::Duration::from_millis(ms.into()));
}

// SAFETY: Execute the real probe inline exactly once as in the original fixture.
#[unsafe(export_name = "kpi_IOCreateThread")]
unsafe extern "C" fn create_thread(callback: unsafe extern "C" fn(Object), arg: Object) -> Object {
    // SAFETY: The service provides a live function and matching argument.
    unsafe { callback(arg) };
    core::ptr::without_provenance_mut(1)
}
