//! Compositor availability, diagnostic switches and accounting.
#![forbid(unsafe_code)]

#[cfg(test)]
pub(crate) mod tests;

#[cfg(all(target_vendor = "apple", not(test)))]
pub(crate) mod draws;
pub(crate) mod report;

use crate::flight::Timing;
use crate::schedule::{HeldClear, Status};
use crate::submission::{Recovery, SLOTS, Slots};
use core::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64};

// The enable check runs before the native compositor lock. Only the lock
// holder changes backend availability, recovery state and the pause deadline.
const UNREAD: u8 = 2;
static ENVIRONMENT: AtomicU8 = AtomicU8::new(UNREAD);
static DEAD: AtomicBool = AtomicBool::new(false);
static RESUME_NS: AtomicU64 = AtomicU64::new(0);

pub enum Path {
    Off,
    On,
    CheckResume,
}

pub fn dead() -> bool {
    DEAD.load(Acquire)
}

// A test backend bypasses PECTIN_WS_GPU from the start of device setup.
#[cfg(any(test, native_failure_test, native_window_test, native_shared_jobs))]
pub fn force_backend() {
    ENVIRONMENT.store(1, Relaxed);
}

pub fn backend_ready(ready: bool) {
    DEAD.store(!ready, Release);
}

#[repr(u32)]
pub enum Startup {
    DeviceFailed,
    BuffersFailed,
    Ready,
}

// The native entry point publishes its initialized flag before opening the
// log. A failed first attempt stays disabled until a backend is installed.
pub fn initialize(
    slots: &mut Slots,
    device: impl FnOnce() -> bool,
    cache: impl FnOnce() -> bool,
    mut allocate: impl FnMut(i32) -> bool,
    report: Option<impl FnOnce(Startup)>,
) -> bool {
    let status = if !device() || !cache() {
        Startup::DeviceFailed
    } else if !(0..SLOTS).all(&mut allocate) {
        Startup::BuffersFailed
    } else {
        slots.initialize();
        Startup::Ready
    };
    let ready = matches!(status, Startup::Ready);
    if let Some(report) = report {
        report(status);
        if !ready {
            backend_ready(false);
        }
    } else {
        // Unlike the first IOKit connection, a replacement test backend
        // explicitly resets availability on success as well as on failure.
        backend_ready(ready);
    }
    ready
}

fn expired(clock: impl FnOnce() -> u64) -> Option<u64> {
    let resume = RESUME_NS.load(Acquire);
    (resume != 0 && clock() >= resume).then_some(resume)
}

pub fn probe(environment: impl FnOnce() -> u8, clock: impl FnOnce() -> u64) -> Path {
    let mut enabled = ENVIRONMENT.load(Relaxed);
    if enabled == UNREAD {
        enabled = u8::from(environment() != b'0');
        ENVIRONMENT.store(enabled, Relaxed);
    }
    if enabled == 0 {
        Path::Off
    } else if expired(clock).is_some() {
        Path::CheckResume
    } else if dead() {
        Path::Off
    } else {
        Path::On
    }
}

// Recheck after taking the lock. The deadline may have moved or another
// caller may already have cleared it. Measure the next burst from the end of
// the pause, even if the first draw comes much later.
pub fn resume(recovery: &mut Recovery, clock: impl FnOnce() -> u64) -> bool {
    let Some(deadline) = expired(clock) else {
        return false;
    };
    recovery.last_failure = deadline;
    RESUME_NS.store(0, Release);
    DEAD.store(false, Release);
    true
}

#[repr(C)]
pub struct Failure {
    number: u64,
    seconds: u64,
}

pub fn failure(recovery: &mut Recovery, held: &mut HeldClear, now: u64) -> Failure {
    let number = increment(&FAILURES, 1);
    *recovery = recovery.failed(now);
    if recovery.delay != 0 {
        // A deferred clear must never overwrite CPU draws made during a pause.
        held.active = false;
        DEAD.store(true, Release);
        RESUME_NS.store(now.wrapping_add(recovery.delay), Release);
    }
    Failure {
        number,
        seconds: recovery.delay / 1_000_000_000,
    }
}

// Only the diagnostic build checks the file. Input is a C string with at
// most 255 bytes. A carriage return terminates a word but cannot start one.
#[repr(C)]
pub struct Switches {
    next: u64,
    bytes: [u8; 256],
}

impl Switches {
    pub fn off(&mut self, now: u64, word: &[u8], read: impl FnOnce(&mut [u8])) -> bool {
        if now >= self.next {
            self.next = now.wrapping_add(500_000_000);
            self.bytes.fill(0);
            read(&mut self.bytes[..255]);
        }
        let text = self.bytes.split(|&b| b == 0).next().unwrap_or_default();
        text.split(|&b| matches!(b, b' ' | b',' | b'\n' | b'\t'))
            .any(|token| {
                token == word
                    || token
                        .strip_prefix(word)
                        .is_some_and(|rest| rest.starts_with(b"\r"))
            })
    }
}

// All writes run under g_lock. WindowServer samples the counters without
// taking that lock, so a snapshot need not describe a single instant.
static DRAWS: AtomicU64 = AtomicU64::new(0);
static TRIANGLES: AtomicU64 = AtomicU64::new(0);
static CLEARS: AtomicU64 = AtomicU64::new(0);
static FUSED: AtomicU64 = AtomicU64::new(0);
static DECLINED: AtomicU64 = AtomicU64::new(0);
static FAILURES: AtomicU64 = AtomicU64::new(0);
static LOGGED: AtomicU32 = AtomicU32::new(0);
static TOTAL: AtomicU64 = AtomicU64::new(0);
static SUBMISSION: AtomicU64 = AtomicU64::new(0);
static WAIT: AtomicU64 = AtomicU64::new(0);
static BATCHES: AtomicU64 = AtomicU64::new(0);

fn increment(counter: &AtomicU64, amount: u64) -> u64 {
    let value = counter.load(Relaxed).wrapping_add(amount);
    counter.store(value, Relaxed);
    value
}

pub fn drawn(vertices: u32, clear: bool) {
    increment(&DRAWS, 1);
    if clear {
        increment(&CLEARS, 1);
    } else {
        increment(&TRIANGLES, u64::from(vertices / 3));
    }
}

pub fn end_encoding(status: Status) -> bool {
    if status.fused {
        increment(&FUSED, 1);
    }
    status.pending
}

// Some declined draws are retried. Bound the detailed log separately
// from the count of draws ultimately handed back to the CPU.
pub fn log_decline() -> u32 {
    let n = LOGGED.load(Relaxed);
    if n == 32 {
        return 0;
    }
    LOGGED.store(n + 1, Relaxed);
    n + 1
}

pub fn declined() {
    increment(&DECLINED, 1);
}

fn timing() -> Timing {
    Timing {
        total: TOTAL.load(Relaxed),
        submission: SUBMISSION.load(Relaxed),
        wait: WAIT.load(Relaxed),
        batches: BATCHES.load(Relaxed),
    }
}

pub fn elapsed(start: u64, end: u64, waiting: bool) {
    let times = timing().elapsed(start, end, waiting);
    TOTAL.store(times.total, Relaxed);
    SUBMISSION.store(times.submission, Relaxed);
    WAIT.store(times.wait, Relaxed);
    BATCHES.store(times.batches, Relaxed);
}

#[repr(C)]
pub struct Statistics {
    draws: u64,
    declined: u64,
    failures: u64,
    tris: u64,
    fused_encs: u64,
    hw_clears: u64,
    timing: Timing,
}

#[cfg(any(test, target_vendor = "apple", native_window_test))]
pub fn statistics() -> Statistics {
    Statistics {
        draws: DRAWS.load(Relaxed),
        declined: DECLINED.load(Relaxed),
        failures: FAILURES.load(Relaxed),
        tris: TRIANGLES.load(Relaxed),
        fused_encs: FUSED.load(Relaxed),
        hw_clears: CLEARS.load(Relaxed),
        timing: timing(),
    }
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Failure>() == 16 && align_of::<Failure>() == 8);
    assert!(offset_of!(Failure, number) == 0 && offset_of!(Failure, seconds) == 8);
    assert!(size_of::<Switches>() == 264 && align_of::<Switches>() == 8);
    assert!(offset_of!(Switches, next) == 0 && offset_of!(Switches, bytes) == 8);
    assert!(size_of::<Statistics>() == 80 && align_of::<Statistics>() == 8);
    assert!(offset_of!(Statistics, draws) == 0 && offset_of!(Statistics, declined) == 8);
    assert!(offset_of!(Statistics, failures) == 16 && offset_of!(Statistics, tris) == 24);
    assert!(offset_of!(Statistics, fused_encs) == 32 && offset_of!(Statistics, hw_clears) == 40);
    assert!(offset_of!(Statistics, timing) == 48);
};
