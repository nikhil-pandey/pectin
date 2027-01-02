//! System management stays accessible during reset. The core and hub do not.
#![forbid(unsafe_code)]

use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

// Mapping writers publish under the buffer lock. Only the hardware queue
// consumes the notification, immediately before submission or at a tile stall.
#[repr(transparent)]
#[derive(Default)]
pub struct MappingChanges(AtomicBool);

impl MappingChanges {
    pub fn publish(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub fn idle(&self) -> bool {
        !self.0.load(Ordering::Acquire)
    }

    pub fn synchronize(&self, force: bool, flush: impl FnOnce() -> bool) -> bool {
        // Claim before flushing so a concurrent publication remains pending.
        if !self.0.swap(false, Ordering::AcqRel) && !force {
            return true;
        }
        if flush() {
            return true;
        }
        self.publish();
        false
    }
}

pub fn transition(
    offset: u32,
    mut write: impl FnMut(u32, u32),
    mut read: impl FnMut(u32) -> u32,
    mut delay: impl FnMut(u32),
) -> bool {
    let power = offset == 0x400;
    write(offset, if power { 1 << 29 } else { 4 });
    for _ in 0..100_000 {
        let phase = read(offset) & 15;
        let busy = if power {
            phase != 0
        } else {
            matches!(phase, 0xa | 0xb)
        };
        if !busy {
            return true;
        }
        delay(1);
    }
    false
}

pub fn finish_writes(mut command: impl FnMut(u32, u32) -> bool) -> bool {
    command(1 << 8, 1 << 8) && command(1 | (2 << 1), 1)
}

pub fn retry_due(now: u64, last_attempt: u64) -> bool {
    now.wrapping_sub(last_attempt) >= 1_000_000
}

#[repr(u8)]
pub enum Readiness {
    Ready,
    Blocked,
    Retry,
}

// The hardware lock serializes attempts. Buffer teardown and statistics
// readers observe the blocked flag and the two counters independently.
#[repr(C)]
#[derive(Default)]
pub struct Recovery {
    pub unavailable: AtomicBool,
    pub last_attempt: AtomicU64,
    pub completed: AtomicU64,
    pub failed: AtomicU64,
}

impl Recovery {
    pub fn readiness(&self, clock: impl FnOnce() -> u64) -> Readiness {
        if !self.unavailable.load(Ordering::Acquire) {
            Readiness::Ready
        } else if retry_due(clock(), self.last_attempt.load(Ordering::Relaxed)) {
            Readiness::Retry
        } else {
            Readiness::Blocked
        }
    }

    pub fn finish(
        &self,
        reset: bool,
        changes: &MappingChanges,
        program: impl FnOnce(),
        flush: impl FnOnce() -> bool,
        clock: impl FnOnce() -> u64,
    ) -> bool {
        // Only SMS is accessible until reset completes. Restore the MMU
        // even if no page-table changes were pending before the reset.
        let ready = reset && {
            program();
            changes.synchronize(true, flush)
        };
        self.last_attempt.store(clock(), Ordering::Relaxed);
        self.unavailable.store(!ready, Ordering::Release);
        let counter = if ready { &self.completed } else { &self.failed };
        counter.fetch_add(1, Ordering::Relaxed);
        ready
    }
}

#[derive(Clone, Copy, PartialEq)]
#[repr(u8)]
pub enum State {
    Free,
    InUse,
    Quarantined,
}

#[repr(C)]
pub struct Reserve {
    pub state: State,
    pub address: u32,
    pub bytes: u32,
}

#[repr(C)]
pub struct Overflow {
    pub handles: [u32; 4],
    pub count: u32,
    pub borrowed: bool,
}

#[repr(C)]
pub struct Retirement {
    pub release: u32,
    pub retained: u32,
}

impl Overflow {
    pub fn borrow(&mut self, pool: &mut Reserve) -> bool {
        if pool.state != State::Free || pool.address == 0 || pool.bytes == 0 || self.borrowed {
            return false;
        }
        pool.state = State::InUse;
        self.borrowed = true;
        true
    }

    // Always consume the ticket. On unconfirmed reset the driver retains
    // the handles and the shared reserve must not be lent out again.
    pub fn retire(&mut self, pool: &mut Reserve, idle: bool) -> Retirement {
        if self.borrowed {
            pool.state = if idle {
                State::Free
            } else {
                State::Quarantined
            };
            self.borrowed = false;
        }
        let count = core::mem::take(&mut self.count);
        if idle {
            Retirement {
                release: count,
                retained: 0,
            }
        } else {
            Retirement {
                release: 0,
                retained: count,
            }
        }
    }
}
